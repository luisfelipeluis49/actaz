use laravel::db::{self, Transaction};

use super::{RequestAction, find_for_firm, record_event_in, revision_conflict};
use crate::models::data_subject_request::TERMINAL_STATUSES;
use crate::models::{DataSubjectRequest, VaultDocument, record_activity};
use crate::services::vault;

pub async fn enqueue_export(
    firm_id: i64,
    request_id: i64,
    actor_user_id: i64,
    expected_revision: i64,
) -> laravel::Result<DataSubjectRequest> {
    let req = find_for_firm(firm_id, request_id).await?;
    ensure_export_allowed(&req, expected_revision)?;
    let action = RequestAction::new(firm_id, request_id, actor_user_id, expected_revision);

    let prev_storage_path = db::transaction(async |tx| {
        let prev_doc_id = reset_export_in(tx, &action).await?;
        let path = if let Some(doc_id) = prev_doc_id {
            vault::erase_document_in(tx, firm_id, doc_id).await?
        } else {
            None
        };
        record_export_requested_in(tx, &action).await?;
        Ok(path)
    })
    .await?;

    if let Some(path) = prev_storage_path {
        let _ = vault::discard_object(&path).await;
    }

    let _ = laravel::queue::dispatch(crate::jobs::GenerateLgpdExport { firm_id, request_id }).await;

    find_for_firm(firm_id, request_id).await
}

fn ensure_export_allowed(req: &DataSubjectRequest, expected_revision: i64) -> laravel::Result<()> {
    if !req.is_export_type() {
        return Err(laravel::abort_with(
            422,
            "A exportação de pacote está disponível apenas para solicitações de acesso ou portabilidade.",
        ));
    }
    if req.status == "identidade_pendente" {
        return Err(laravel::abort_with(
            422,
            "Verifique a identidade do titular antes de gerar o pacote de exportação.",
        ));
    }
    if TERMINAL_STATUSES.contains(&req.status.as_str()) {
        return Err(laravel::abort_with(
            422,
            "Não é possível gerar pacote de exportação para uma solicitação encerrada.",
        ));
    }
    if req.export_status.as_deref() == Some("processing") {
        return Err(laravel::abort_with(
            409,
            "A geração do pacote de exportação já está em andamento.",
        ));
    }
    if req.revision != expected_revision {
        return Err(revision_conflict());
    }
    Ok(())
}

/// Locks the request, resets its export state and returns the previous export document, if any.
async fn record_export_requested_in(tx: &mut Transaction<'_>, action: &RequestAction) -> laravel::Result<()> {
    record_event_in(
        tx,
        action.firm_id,
        action.request_id,
        Some(action.actor_user_id),
        "staff",
        "export_requested",
        None,
        None,
        Some("Geração do pacote de exportação solicitada."),
    )
    .await
}

async fn reset_export_in(tx: &mut Transaction<'_>, action: &RequestAction) -> laravel::Result<Option<i64>> {
    let prev_doc_id = tx
        .query(
            "SELECT export_vault_document_id FROM data_subject_requests
             WHERE firm_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(action.firm_id)
        .bind(action.request_id)
        .scalar::<Option<i64>>()
        .await?
        .flatten();

    let updated = tx
        .query(
            "UPDATE data_subject_requests
             SET export_status = 'pending',
                 export_vault_document_id = NULL,
                 export_expires_at = NULL,
                 export_error_code = NULL,
                 status = CASE WHEN status = 'recebida' THEN 'em_analise' ELSE status END,
                 revision = revision + 1,
                 updated_at = now()
             WHERE firm_id = $1 AND id = $2 AND revision = $3
               AND status IN ('recebida', 'em_analise')
               AND export_status IS DISTINCT FROM 'processing'",
        )
        .bind(action.firm_id)
        .bind(action.request_id)
        .bind(action.expected_revision)
        .update()
        .await?;
    if updated != 1 {
        return Err(laravel::abort_with(
            409,
            "A solicitação foi alterada ou já está em processamento. Recarregue a página antes de continuar.",
        ));
    }
    Ok(prev_doc_id)
}

pub async fn download_export(
    firm_id: i64,
    request_id: i64,
    actor_kind: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<Vec<u8>> {
    let req = find_for_firm(firm_id, request_id).await?;
    if req.export_status.as_deref() != Some("ready") {
        return Err(laravel::abort(404));
    }
    ensure_not_expired(firm_id, request_id, &req).await?;

    let doc_id = req.export_vault_document_id.ok_or_else(|| laravel::abort(404))?;
    let doc = load_export_document(firm_id, doc_id).await?;

    let bytes = vault::contents(&doc).await?;
    if let Some(uid) = actor_user_id {
        vault::record_download(uid, &doc).await?;
    }

    record_download_in(firm_id, request_id, actor_kind, actor_user_id).await?;
    Ok(bytes)
}

async fn record_download_in(
    firm_id: i64,
    request_id: i64,
    actor_kind: &str,
    actor_user_id: Option<i64>,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        record_event_in(
            tx,
            firm_id,
            request_id,
            actor_user_id,
            actor_kind,
            "export_downloaded",
            None,
            None,
            None,
        )
        .await
    })
    .await?;

    record_activity(
        Some(firm_id),
        actor_user_id,
        "lgpd.export.downloaded",
        Some("data_subject_request"),
        Some(request_id),
        serde_json::json!({ "actor_kind": actor_kind }),
    )
    .await?;
    Ok(())
}

/// Marks the export expired (and refuses the download) once its link has lapsed.
async fn ensure_not_expired(firm_id: i64, request_id: i64, req: &DataSubjectRequest) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    if req.export_expires_at.is_none_or(|exp| exp <= now) {
        db::query!(
            "UPDATE data_subject_requests SET export_status = 'expired', updated_at = now()
             WHERE firm_id = {firm_id} AND id = {request_id} AND export_status = 'ready'"
        )
        .update()
        .await?;
        return Err(laravel::abort_with(
            410,
            "O link de exportação expirou. Solicite a geração de um novo pacote.",
        ));
    }
    Ok(())
}

async fn load_export_document(firm_id: i64, doc_id: i64) -> laravel::Result<VaultDocument> {
    VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(doc_id) & VaultDocument::erased_at.is_null())
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}
