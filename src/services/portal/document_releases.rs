//! Documents of the firm that staff released to a client, one at a time (#519, ADR 0058).
//!
//! A row in `portal_document_releases` means "released". Taking a document back deletes the row, and so does whatever
//! ends the release: the case is sealed or gets another client, the client loses the portal, or the document is
//! restricted, removed, erased or moved (a trigger on `vault_documents`). Nothing comes back by itself.

use crate::models::{LEVEL_NORMAL, LegalCase, record_activity};
use crate::services::crm_funnel::hold_firm;
use crate::support::lenient_encrypted::{LenientEncrypted, shown};
use crate::support::pseudonym::readable_name;
use crate::support::validation::field_error;
use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::time::Timestamp;
use serde_json::json;

use super::{access, record_audit, withdraw_empty_notices};

/// A document the client may open now, in the version that was released.
#[derive(db::FromRow)]
pub struct ReleasedDocument {
    pub id: i64,
    pub public_id: String,
    pub legal_case_id: i64,
    pub vault_document_id: i64,
    pub version_number: i32,
    /// The name staff gave it for the client. The title in the Vault may say more than the client should read.
    pub name: LenientEncrypted<String>,
    pub mime_type: String,
    pub released_at: Timestamp,
    pub announced_by_mail_id: Option<i64>,
}

impl ReleasedDocument {
    /// The name for the client's page. The file still opens when no key opens its name (#519).
    pub fn name_for_client(&self) -> String {
        self.name
            .for_client("portal_document_releases", self.id)
            .unwrap_or_default()
    }

    /// The name for the file, `None` when it cannot be read.
    pub fn file_name(&self) -> Option<&str> {
        let name = self.name.read("portal_document_releases", self.id).ok().flatten();
        name.map(String::as_str)
    }
}

/// Every document this contact may open now, newest first. `legal_case_id` and `public_id` narrow it down.
pub async fn released_documents(
    firm_id: i64,
    contact_id: i64,
    legal_case_id: Option<i64>,
    public_id: Option<&str>,
) -> laravel::Result<Vec<ReleasedDocument>> {
    let cases = LegalCase::ids_released_to_client(firm_id, contact_id).await?;
    if cases.is_empty() {
        return Ok(Vec::new());
    }
    db::query!(
        "SELECT r.id, r.public_id, r.legal_case_id, r.vault_document_id, r.version_number, r.name_encrypted AS name,
                v.mime_type, r.released_at, r.announced_by_mail_id
         FROM portal_document_releases r
         JOIN vault_documents d ON d.firm_id = r.firm_id AND d.id = r.vault_document_id
         JOIN vault_document_versions v ON v.firm_id = r.firm_id AND v.document_id = r.vault_document_id
              AND v.version_number = r.version_number
         WHERE r.firm_id = {firm_id} AND r.contact_id = {contact_id} AND r.legal_case_id IN ({...cases})
           AND ({legal_case_id}::bigint IS NULL OR r.legal_case_id = {legal_case_id})
           AND ({public_id}::text IS NULL OR r.public_id = {public_id})
           AND d.legal_case_id = r.legal_case_id AND d.confidentiality_level = {LEVEL_NORMAL}
           AND d.deleted_at IS NULL AND d.erased_at IS NULL AND v.erased_at IS NULL
         ORDER BY r.released_at DESC, r.id DESC"
    )
    .select_as::<ReleasedDocument>()
    .await
}

/// The document behind an address of the portal, or `404`.
pub async fn find_released_document(
    firm_id: i64,
    contact_id: i64,
    public_id: &str,
) -> laravel::Result<ReleasedDocument> {
    if !super::is_public_id(public_id) {
        return Err(laravel::abort(404));
    }
    released_documents(firm_id, contact_id, None, Some(public_id))
        .await?
        .pop()
        .ok_or_else(|| laravel::abort(404))
}

/// Notes a download just before the file leaves. The release is checked again, since reading the file takes a while:
/// `404` when it ended in between.
pub async fn record_download(
    firm_id: i64,
    contact_id: i64,
    public_id: &str,
    (ip, user_agent): (Option<&str>, Option<&str>),
) -> laravel::Result<()> {
    access::ensure_live(firm_id, contact_id).await?;
    let document = find_released_document(firm_id, contact_id, public_id).await?;
    let now = laravel::now().timestamp();
    let noted = db::query!(
        "UPDATE portal_document_releases SET first_downloaded_at = COALESCE(first_downloaded_at, {now})
         WHERE firm_id = {firm_id} AND id = {document.id}"
    )
    .update()
    .await?;
    if noted != 1 {
        return Err(laravel::abort(404));
    }
    record_audit(
        firm_id,
        Some(contact_id),
        Some(document.legal_case_id),
        None,
        "portal.document.downloaded",
        ip,
        user_agent,
        json!({ "vault_document_id": document.vault_document_id, "version": document.version_number }),
    )
    .await
}

/// A released document as staff see it at the case.
#[derive(serde::Serialize)]
pub struct CaseRelease {
    pub id: i64,
    pub vault_document_id: i64,
    pub name: String,
    pub released_at: Timestamp,
    pub released_by: Option<String>,
    pub first_downloaded_at: Option<Timestamp>,
    /// The firm added a version after the release. The client still gets the released one.
    pub has_newer_version: bool,
}

#[derive(db::FromRow)]
struct CaseReleaseRow {
    id: i64,
    vault_document_id: i64,
    name: LenientEncrypted<String>,
    released_at: Timestamp,
    released_by: Option<String>,
    first_downloaded_at: Option<Timestamp>,
    has_newer_version: bool,
}

/// What is released of a case, newest first.
pub async fn releases_of_case(firm_id: i64, legal_case_id: i64) -> laravel::Result<Vec<CaseRelease>> {
    let rows = db::query!(
        "SELECT r.id, r.vault_document_id, r.name_encrypted AS name, r.released_at, u.name AS released_by,
                r.first_downloaded_at, d.current_version_number > r.version_number AS has_newer_version
         FROM portal_document_releases r
         JOIN vault_documents d ON d.firm_id = r.firm_id AND d.id = r.vault_document_id
         LEFT JOIN users u ON u.id = r.released_by_id
         WHERE r.firm_id = {firm_id} AND r.legal_case_id = {legal_case_id}
         ORDER BY r.released_at DESC, r.id DESC"
    )
    .select_as::<CaseReleaseRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| CaseRelease {
            id: row.id,
            vault_document_id: row.vault_document_id,
            name: shown(&row.name, "portal_document_releases", row.id),
            released_at: row.released_at,
            released_by: row.released_by.as_deref().map(readable_name),
            first_downloaded_at: row.first_downloaded_at,
            has_newer_version: row.has_newer_version,
        })
        .collect())
}

pub struct NewDocumentRelease<'a> {
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub vault_document_id: i64,
    /// The version that staff saw. When the document has another one by now, nothing goes out.
    pub version_number: i32,
    /// What the client reads.
    pub name: &'a str,
    pub actor_user_id: i64,
}

/// Releases the current version of a document to the client of its case, and returns that client. The case and the
/// document stay locked until then, so neither can be sealed, restricted or given to somebody else in between.
pub async fn release_document(release: NewDocumentRelease<'_>) -> laravel::Result<i64> {
    let name_encrypted = crypt::encrypt_string(release.name)?;
    db::transaction(async |tx| {
        // The firm first, as finance and a save of the case do: the rows below point to it.
        hold_firm(tx, release.firm_id).await?;
        let contact_id = lock_client_of_case(tx, &release).await?;
        lock_document_to_release(tx, &release).await?;
        insert_release(tx, &release, contact_id, &name_encrypted).await?;
        audit_staff_act(
            release.firm_id,
            (contact_id, release.legal_case_id),
            release.actor_user_id,
            "released",
            release.vault_document_id,
        )
        .await?;
        Ok(contact_id)
    })
    .await
}

async fn insert_release(
    tx: &mut Transaction<'_>,
    release: &NewDocumentRelease<'_>,
    contact_id: i64,
    name_encrypted: &str,
) -> laravel::Result<()> {
    let inserted = tx
        .query(
            "INSERT INTO portal_document_releases (firm_id, public_id, legal_case_id, contact_id, vault_document_id,
                 version_number, name_encrypted, released_by_id, released_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (firm_id, vault_document_id) DO NOTHING RETURNING id",
        )
        .bind(release.firm_id)
        .bind(super::new_public_id())
        .bind(release.legal_case_id)
        .bind(contact_id)
        .bind(release.vault_document_id)
        .bind(release.version_number)
        .bind(name_encrypted)
        .bind(release.actor_user_id)
        .bind(laravel::now().timestamp())
        .scalar::<i64>()
        .await?;
    match inserted {
        Some(_) => Ok(()),
        None => Err(field_error("vault_document_id", "Este documento já está no portal.")),
    }
}

async fn lock_client_of_case(tx: &mut Transaction<'_>, release: &NewDocumentRelease<'_>) -> laravel::Result<i64> {
    tx.query("SELECT id FROM legal_cases WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(release.firm_id)
        .bind(release.legal_case_id)
        .scalar::<i64>()
        .await?;
    let legal_case = LegalCase::query()
        .filter(LegalCase::firm_id.eq(release.firm_id) & LegalCase::id.eq(release.legal_case_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !legal_case.can_be_released_to_client() {
        return Err(field_error(
            "vault_document_id",
            "Processos em segredo de justiça não podem mostrar documentos no portal.",
        ));
    }
    legal_case
        .contact_id
        .ok_or_else(|| field_error("vault_document_id", "Escolha antes o cliente deste processo."))
}

/// Holds a document that may go to the client, in the version that staff saw. A file a client sent is not one: its
/// sender has it already, and the client of the case can be another person by now.
async fn lock_document_to_release(tx: &mut Transaction<'_>, release: &NewDocumentRelease<'_>) -> laravel::Result<()> {
    let (level, current_version) = tx
        .query(
            "SELECT confidentiality_level, current_version_number FROM vault_documents
             WHERE firm_id = $1 AND id = $2 AND legal_case_id = $3 AND deleted_at IS NULL AND erased_at IS NULL
               AND portal_requirement_id IS NULL
             FOR UPDATE",
        )
        .bind(release.firm_id)
        .bind(release.vault_document_id)
        .bind(release.legal_case_id)
        .select_one_as::<(String, i32)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if level != LEVEL_NORMAL {
        return Err(field_error(
            "vault_document_id",
            "Este documento é restrito e não pode ir para o portal. Para liberar, mude antes a confidencialidade dele \
             no Cofre para normal.",
        ));
    }
    if current_version != release.version_number {
        return Err(field_error(
            "vault_document_id",
            "Há uma versão mais nova deste documento. Confira-a e libere de novo.",
        ));
    }
    Ok(())
}

/// Takes a document back. The client no longer finds it from this moment on.
pub async fn withdraw_document(
    firm_id: i64,
    legal_case_id: i64,
    release_id: i64,
    actor_user_id: i64,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let (contact_id, document_id) = tx
            .query(
                "DELETE FROM portal_document_releases WHERE firm_id = $1 AND legal_case_id = $2 AND id = $3
                 RETURNING contact_id, vault_document_id",
            )
            .bind(firm_id)
            .bind(legal_case_id)
            .bind(release_id)
            .select_one_as::<(i64, i64)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        audit_staff_act(
            firm_id,
            (contact_id, legal_case_id),
            actor_user_id,
            "withdrawn",
            document_id,
        )
        .await?;
        withdraw_empty_notices(firm_id, contact_id).await
    })
    .await
}

/// In the log of the portal and in the history of the firm. Both name the document by its number: a title may say too
/// much.
async fn audit_staff_act(
    firm_id: i64,
    (contact_id, legal_case_id): (i64, i64),
    actor_user_id: i64,
    act: &str,
    vault_document_id: i64,
) -> laravel::Result<()> {
    record_audit(
        firm_id,
        Some(contact_id),
        Some(legal_case_id),
        Some(actor_user_id),
        &format!("portal.document.{act}"),
        None,
        None,
        json!({ "vault_document_id": vault_document_id }),
    )
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        &format!("vault_document.portal_{act}"),
        Some("VaultDocument"),
        Some(vault_document_id),
        json!({ "legal_case_id": legal_case_id }),
    )
    .await?;
    Ok(())
}

/// Which releases end, and why nobody took them back by hand.
#[derive(Clone, Copy)]
pub(super) enum EndOf {
    Case(i64),
    Contact(i64),
}

/// Ends the releases of a case, or of a client.
pub(super) async fn end_document_releases(firm_id: i64, end: EndOf) -> laravel::Result<()> {
    let (case_id, contact_id) = match end {
        EndOf::Case(id) => (Some(id), None),
        EndOf::Contact(id) => (None, Some(id)),
    };
    db::query!(
        "WITH ended AS (
             DELETE FROM portal_document_releases
             WHERE firm_id = {firm_id} AND (legal_case_id = {case_id}::bigint OR contact_id = {contact_id}::bigint)
             RETURNING firm_id, contact_id, legal_case_id, vault_document_id
         )
         INSERT INTO portal_audit_logs (firm_id, contact_id, legal_case_id, action, metadata)
         SELECT firm_id, contact_id, legal_case_id, 'portal.document.release_ended',
                jsonb_build_object('vault_document_id', vault_document_id)
         FROM ended"
    )
    .insert()
    .await?;
    Ok(())
}
