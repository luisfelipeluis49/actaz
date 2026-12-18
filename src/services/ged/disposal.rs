use laravel::crypt;
use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil;
use serde_json::json;

use super::policy::DueDocumentItem;
use crate::models::{STATE_ARQUIVADO, STATE_RETENCAO, User, VaultDocument, record_activity};
use crate::services::crm_funnel::field_error;
use crate::services::retention::{self, FINAL_STATUSES};
use crate::services::vault;

#[derive(FromRow)]
struct CaseState {
    status: String,
    closed_on: Option<civil::Date>,
}

pub(super) async fn disposal_blocker_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc: &VaultDocument,
    today: civil::Date,
) -> laravel::Result<Option<String>> {
    if doc.legal_hold {
        return Ok(Some("Documento sob bloqueio legal (legal hold).".to_string()));
    }
    if doc.retention_obligation {
        return Ok(Some("Documento marcado com obrigação de retenção.".to_string()));
    }
    let Some(ends_on) = doc.retention_ends_on else {
        return Ok(Some(
            "Prazo de retenção ainda não iniciado ou processo ativo.".to_string(),
        ));
    };
    if ends_on >= today {
        return Ok(Some("Prazo de retenção ainda em curso.".to_string()));
    }
    if let Some(case_id) = doc.legal_case_id
        && !case_is_archived(tx, firm_id, case_id).await?
    {
        return Ok(Some(
            "Processo vinculado ainda está ativo ou sem arquivamento definitivo.".to_string(),
        ));
    }
    if let Some(contact_id) = doc.contact_id
        && lgpd_erasure_open(tx, firm_id, contact_id).await?
    {
        return Ok(Some(
            "Existe solicitação de eliminação LGPD (#76) em aberto para o titular; conclua o fluxo LGPD primeiro."
                .to_string(),
        ));
    }
    Ok(None)
}

/// A linked case blocks disposal until it is in a final status with a closing date.
async fn case_is_archived(tx: &mut Transaction<'_>, firm_id: i64, case_id: i64) -> laravel::Result<bool> {
    let case_row = tx
        .query("SELECT status, closed_on FROM legal_cases WHERE firm_id = $1 AND id = $2")
        .bind(firm_id)
        .bind(case_id)
        .select_one_as::<CaseState>()
        .await?;
    Ok(case_row
        .as_ref()
        .is_some_and(|c| FINAL_STATUSES.contains(&c.status.as_str()) && c.closed_on.is_some()))
}

async fn lgpd_erasure_open(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    let open_lgpd = tx
        .query(
            "SELECT EXISTS(
                SELECT 1 FROM data_subject_requests
                WHERE firm_id = $1 AND contact_id = $2
                  AND request_type IN ('eliminacao', 'anonimizacao_bloqueio_eliminacao')
                  AND status NOT IN ('atendida', 'negada', 'cancelada')
             )",
        )
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    Ok(open_lgpd)
}

pub async fn list_due_documents(
    firm_id: i64,
    user: &User,
    today: civil::Date,
) -> laravel::Result<Vec<DueDocumentItem>> {
    let docs = load_due_candidates(firm_id).await?;
    let mut out = Vec::new();
    for doc in docs {
        if doc.lifecycle_state != STATE_ARQUIVADO && doc.lifecycle_state != STATE_RETENCAO {
            continue;
        }
        let Some(ends_on) = doc.retention_ends_on else {
            continue;
        };
        if ends_on >= today {
            continue;
        }
        let title = due_document_title(user, &doc).await;
        let (blocked_reason, pending_request_id) =
            db::transaction(async |tx| due_blockers_in(tx, firm_id, &doc, today).await).await?;
        out.push(DueDocumentItem {
            id: doc.id,
            title,
            kind: doc.kind,
            lifecycle_state: doc.lifecycle_state,
            sha256: doc.sha256,
            retention_ends_on: ends_on,
            legal_hold: doc.legal_hold,
            legal_case_id: doc.legal_case_id,
            blocked_reason,
            pending_request_id,
        });
    }
    Ok(out)
}

async fn load_due_candidates(firm_id: i64) -> laravel::Result<Vec<VaultDocument>> {
    VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::erased_at.is_null()
                & VaultDocument::retention_ends_on.is_not_null(),
        )
        .order_by(VaultDocument::retention_ends_on.asc())
        .order_by(VaultDocument::id.asc())
        .limit(100)
        .get()
        .await
}

/// The real title for readers allowed to see the document, a generic one otherwise.
async fn due_document_title(user: &User, doc: &VaultDocument) -> String {
    let visible = doc.is_visible_to(user).await.unwrap_or(false);
    if visible {
        vault::title(doc).unwrap_or_else(|_| format!("Documento #{}", doc.id))
    } else {
        format!("Documento restrito #{}", doc.id)
    }
}

async fn due_blockers_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc: &VaultDocument,
    today: civil::Date,
) -> laravel::Result<(Option<String>, Option<i64>)> {
    let blocked_reason = disposal_blocker_in(tx, firm_id, doc, today).await?;
    let pending_request_id = tx
        .query(
            "SELECT r.id
             FROM vault_disposal_request_items i
             JOIN vault_disposal_requests r ON r.firm_id = i.firm_id AND r.id = i.disposal_request_id
             WHERE i.firm_id = $1 AND i.document_id = $2 AND r.status = 'pending'
             LIMIT 1",
        )
        .bind(firm_id)
        .bind(doc.id)
        .scalar::<i64>()
        .await?;
    Ok((blocked_reason, pending_request_id))
}

/// Checks the reason and document list, then returns the document ids sorted and without duplicates.
fn unique_disposal_ids(reason: &str, document_ids: &[i64]) -> laravel::Result<Vec<i64>> {
    if reason.trim().is_empty() {
        return Err(field_error("reason", "Informe a justificativa para a eliminação."));
    }
    if document_ids.is_empty() {
        return Err(field_error(
            "document_ids",
            "Selecione ao menos um documento para eliminação.",
        ));
    }
    let mut unique_ids: Vec<i64> = document_ids.to_vec();
    unique_ids.sort_unstable();
    unique_ids.dedup();
    Ok(unique_ids)
}

pub async fn request_disposal(
    firm_id: i64,
    actor_user_id: i64,
    document_ids: &[i64],
    reason: &str,
) -> laravel::Result<i64> {
    let unique_ids = unique_disposal_ids(reason, document_ids)?;
    let today = retention::today()?;
    let reason_enc = crypt::encrypt_string(reason.trim())?;

    Box::pin(db::transaction(async |tx| {
        request_in_tx(tx, firm_id, actor_user_id, &unique_ids, today, reason_enc).await
    }))
    .await
}

async fn request_in_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_user_id: i64,
    unique_ids: &[i64],
    today: civil::Date,
    reason_enc: String,
) -> laravel::Result<i64> {
    let mut locked_docs = Vec::with_capacity(unique_ids.len());
    for doc_id in unique_ids {
        let doc = lock_disposal_candidate(tx, firm_id, *doc_id).await?;
        ensure_disposal_candidate(tx, firm_id, &doc, today).await?;
        locked_docs.push(doc);
    }

    let request_id = insert_disposal_request(tx, firm_id, actor_user_id, reason_enc).await?;
    insert_request_items(tx, firm_id, request_id, &locked_docs).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "vault_document.disposal_requested",
        Some("VaultDisposalRequest"),
        Some(request_id),
        json!({ "document_count": locked_docs.len() }),
    )
    .await?;

    Ok(request_id)
}

async fn lock_disposal_candidate(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
) -> laravel::Result<VaultDocument> {
    let Some(doc) = tx
        .query(
            "SELECT * FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND erased_at IS NULL
             FOR UPDATE",
        )
        .bind(firm_id)
        .bind(doc_id)
        .select_one_as::<VaultDocument>()
        .await?
    else {
        return Err(laravel::abort(404));
    };
    Ok(doc)
}

/// A document may enter disposal only when archived or in retention, unblocked, and not already pending.
async fn ensure_disposal_candidate(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc: &VaultDocument,
    today: civil::Date,
) -> laravel::Result<()> {
    if doc.lifecycle_state != STATE_ARQUIVADO && doc.lifecycle_state != STATE_RETENCAO {
        return Err(field_error(
            "document_ids",
            "Apenas documentos arquivados ou em retenção podem entrar em eliminação.",
        ));
    }
    if let Some(reason_msg) = disposal_blocker_in(tx, firm_id, doc, today).await? {
        return Err(field_error("document_ids", &reason_msg));
    }
    let already_pending = tx
        .query(
            "SELECT EXISTS(
                SELECT 1 FROM vault_disposal_request_items i
                JOIN vault_disposal_requests r ON r.firm_id = i.firm_id AND r.id = i.disposal_request_id
                WHERE i.firm_id = $1 AND i.document_id = $2 AND r.status = 'pending'
             )",
        )
        .bind(firm_id)
        .bind(doc.id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if already_pending {
        return Err(field_error(
            "document_ids",
            "Já existe solicitação de eliminação pendente para um dos documentos selecionados.",
        ));
    }
    Ok(())
}

async fn insert_disposal_request(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    actor_user_id: i64,
    reason_enc: String,
) -> laravel::Result<i64> {
    tx.query(
        "INSERT INTO vault_disposal_requests (firm_id, requested_by_id, reason_encrypted, status)
         VALUES ($1, $2, $3, 'pending')
         RETURNING id",
    )
    .bind(firm_id)
    .bind(actor_user_id)
    .bind(reason_enc)
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

async fn insert_request_items(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    request_id: i64,
    docs: &[VaultDocument],
) -> laravel::Result<()> {
    for doc in docs {
        tx.query(
            "INSERT INTO vault_disposal_request_items (firm_id, disposal_request_id, document_id, sha256)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(firm_id)
        .bind(request_id)
        .bind(doc.id)
        .bind(&doc.sha256)
        .insert()
        .await?;
    }
    Ok(())
}
