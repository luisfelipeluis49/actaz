use laravel::db::query;

use crate::models::vault_document::STATE_APROVADO;
use crate::models::{LEVEL_NORMAL, SignatureRequest, User, VaultDocument};
use crate::services::vault;

use super::locks::case_is_sealed;
use super::{EventRow, EventView, PDF_MIME, SignerRow, SignerView};
use crate::support::lenient_encrypted::shown;
use crate::support::pseudonym::readable_name;

/// Read model for the Assinaturas page: the request, its signers (decrypted for members with the permission only)
/// and its title when the document still exists and the viewer may see it.
pub struct RequestView {
    pub request: SignatureRequest,
    pub document_title: Option<String>,
    pub signers: Vec<SignerView>,
}

/// Requests whose document the viewer cannot see are left out entirely, as the Vault leaves them out.
pub async fn views_for(user: &User, firm_id: i64, can_manage: bool, limit: i64) -> laravel::Result<Vec<RequestView>> {
    let requests = SignatureRequest::query()
        .filter(SignatureRequest::firm_id.eq(firm_id))
        .order_by(SignatureRequest::id.desc())
        .limit(u64::try_from(limit).unwrap_or(200))
        .get()
        .await?;
    let mut out = Vec::with_capacity(requests.len());
    for request in requests {
        let document = match request.vault_document_id {
            Some(document_id) => {
                VaultDocument::query()
                    .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(document_id))
                    .first()
                    .await?
            }
            None => None,
        };
        let document_title = match &document {
            Some(doc) if doc.is_visible_to(user).await? => Some(vault::shown_title(doc)),
            Some(_) => continue,
            None => None,
        };
        let signers = if can_manage {
            signer_views(firm_id, request.id).await?
        } else {
            Vec::new()
        };
        out.push(RequestView {
            request,
            document_title,
            signers,
        });
    }
    Ok(out)
}

pub async fn signer_views(firm_id: i64, request_id: i64) -> laravel::Result<Vec<SignerView>> {
    let rows = query!(
        "SELECT id, position, name_encrypted, email_encrypted, status,
                to_char(signed_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS signed_at
            FROM signature_signers WHERE firm_id = {firm_id} AND request_id = {request_id} ORDER BY position"
    )
    .select_as::<SignerRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| SignerView {
            position: row.position,
            name: shown(&row.name_encrypted, "signature_signers", row.id),
            email: shown(&row.email_encrypted, "signature_signers", row.id),
            status: row.status,
            signed_at: row.signed_at,
        })
        .collect())
}

pub async fn events_for(firm_id: i64, request_id: i64) -> laravel::Result<Vec<EventView>> {
    let rows = query!(
        "SELECT event.action, event.from_status, event.to_status,
                COALESCE(users.name, event.actor_pseudonym) AS actor,
                to_char(event.created_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS created_at
            FROM signature_events AS event
            LEFT JOIN users ON users.id = event.actor_user_id
            WHERE event.firm_id = {firm_id} AND event.request_id = {request_id}
            ORDER BY event.id"
    )
    .select_as::<EventRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| EventView {
            action: row.action,
            from_status: row.from_status,
            to_status: row.to_status,
            actor: row.actor.as_deref().map(readable_name),
            created_at: row.created_at,
        })
        .collect())
}

/// Documents a member may pick: approved, PDF, normal confidentiality, not in a sealed case, and visible to them.
pub async fn eligible_documents(user: &User, firm_id: i64) -> laravel::Result<Vec<(i64, String)>> {
    let approved = STATE_APROVADO;
    let normal = LEVEL_NORMAL;
    let pdf = PDF_MIME;
    let ids = query!(
        "SELECT id FROM vault_documents
            WHERE firm_id = {firm_id} AND lifecycle_state = {approved} AND confidentiality_level = {normal}
                AND mime_type = {pdf} AND deleted_at IS NULL AND erased_at IS NULL
            ORDER BY id DESC LIMIT 200"
    )
    .select_as::<i64>()
    .await?;
    let mut out = Vec::new();
    for id in ids {
        let Some(doc) = VaultDocument::query()
            .filter(VaultDocument::firm_id.eq(firm_id) & VaultDocument::id.eq(id))
            .first()
            .await?
        else {
            continue;
        };
        if !doc.is_visible_to(user).await? {
            continue;
        }
        if let Some(case_id) = doc.legal_case_id
            && case_is_sealed(firm_id, case_id).await?
        {
            continue;
        }
        out.push((doc.id, vault::shown_title(&doc)));
    }
    Ok(out)
}
