use laravel::auth::Authenticated;
use laravel::db;
use laravel::prelude::*;

use super::{PATH, find_document, visible_case_for_document};
use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::confidentiality::level_rank;
use crate::models::{User, VaultDocument, VaultDocumentPolicy, record_activity};
use crate::services::crm_funnel::field_error;
use crate::services::{portal, vault};

pub(super) async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let mut document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    if document.retention_obligation || document.source_filing_proof_id.is_some() || document.kind == "receipt" {
        return Err(field_error(
            "document",
            "Este documento está sujeito a prazo legal de guarda e não pode ser removido antes do término.",
        ));
    }
    user.authorize(VaultDocumentPolicy::delete, &document).await?;
    vault::soft_delete(user.id, &mut document).await?;
    stop_empty_notices(&document).await?;
    Ok(Redirect::to(PATH).with("status", "Documento removido do Cofre."))
}

/// The database ends the release of a document that is removed or restricted (ADR 0058). The e-mail about it may still
/// wait.
async fn stop_empty_notices(document: &VaultDocument) -> laravel::Result<()> {
    match document.legal_case_id {
        Some(case_id) => portal::withdraw_empty_notices_of_case(document.firm_id, case_id).await,
        None => Ok(()),
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateVaultConfidentialityInput {
    #[validate(required, one_of(["normal", "confidencial", "sigiloso"]))]
    pub confidentiality_level: String,
    #[validate(max_length(500))]
    pub reason: Option<String>,
}

pub(super) async fn update_confidentiality(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<i64>,
    Valid(input): Valid<UpdateVaultConfidentialityInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let document = find_document(ctx.firm.id, id).await?;
    let _legal_case = visible_case_for_document(&user, ctx.firm.id, &document).await?;
    if !document.is_visible_to(&user).await? {
        return Err(laravel::abort(404));
    }
    user.authorize(VaultDocumentPolicy::delete, &document).await?;

    let current = document.confidentiality_level.clone();
    let target = input.confidentiality_level.clone();
    if current == target {
        return Ok(Redirect::to(PATH));
    }
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(str::to_string);
    if level_rank(&target) < level_rank(&current) && reason.is_none() {
        return Err(field_error(
            "reason",
            "Informe o motivo para reduzir o nível de confidencialidade do documento.",
        ));
    }

    let change = ConfidentialityChange {
        from: current,
        to: target,
        reason,
    };
    save_confidentiality(ctx.firm.id, user.id, document.id, change).await?;
    stop_empty_notices(&document).await?;
    Ok(Redirect::to(PATH).with("status", "Confidencialidade do documento atualizada."))
}

struct ConfidentialityChange {
    from: String,
    to: String,
    reason: Option<String>,
}

async fn save_confidentiality(
    firm_id: i64,
    user_id: i64,
    document_id: i64,
    change: ConfidentialityChange,
) -> laravel::Result<()> {
    let target = &change.to;
    db::transaction(async |_| {
        db::query!(
            "UPDATE vault_documents SET confidentiality_level = {target}, updated_at = NOW()
             WHERE firm_id = {firm_id} AND id = {document_id}"
        )
        .update()
        .await?;
        record_activity(
            Some(firm_id),
            Some(user_id),
            "vault_document.confidentiality_changed",
            Some("VaultDocument"),
            Some(document_id),
            serde_json::json!({
                "from": change.from,
                "to": change.to,
                "reason": change.reason,
            }),
        )
        .await?;
        Ok(())
    })
    .await
}
