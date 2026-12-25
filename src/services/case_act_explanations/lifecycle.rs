//! Privacy, resealing, key rotation, member removal, contact merge, erasure, and LGPD export (#220, ADR 0082).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, FromRow, Transaction};
use laravel::time::civil::Date;
use serde::Serialize;

use crate::models::LegalCase;
use crate::models::case_act_explanation::{SOURCE_PUBLICATION, STATUS_REJECTED};
use crate::models::confidentiality::LEVEL_NORMAL;

#[derive(Serialize)]
pub struct ExportedCaseActExplanation {
    pub id: i64,
    pub legal_case_id: i64,
    pub source_kind: String,
    pub act_kind: String,
    pub act_date: Option<Date>,
    pub status: String,
    pub explanation: String,
    pub approved_at: Option<i64>,
}

#[derive(FromRow)]
struct ExportRow {
    id: i64,
    legal_case_id: i64,
    source_kind: String,
    act_kind: String,
    act_date: Option<Date>,
    status: String,
    approved_text_encrypted: Encrypted<String>,
    portal_visible: bool,
    confidentiality_level: String,
    approved_at: Option<i64>,
}

impl From<ExportRow> for ExportedCaseActExplanation {
    fn from(row: ExportRow) -> Self {
        Self {
            id: row.id,
            legal_case_id: row.legal_case_id,
            source_kind: row.source_kind,
            act_kind: row.act_kind,
            act_date: row.act_date,
            status: row.status,
            explanation: row.approved_text_encrypted.as_str().to_string(),
            approved_at: row.approved_at,
        }
    }
}

#[derive(FromRow)]
struct EncryptedTripleRow {
    id: i64,
    firm_id: i64,
    structured_facts_json_encrypted: Encrypted<String>,
    draft_text_encrypted: Encrypted<String>,
    approved_text_encrypted: Option<Encrypted<String>>,
}

/// Immediately hides and revokes all explanations when a case is sealed (`services::case_sealing`).
pub async fn revoke_for_sealed_case(firm_id: i64, case_id: i64) -> laravel::Result<u64> {
    db::query!(
        "UPDATE case_act_explanations
         SET portal_visible = FALSE,
             status = CASE WHEN status IN ('draft', 'approved') THEN {STATUS_REJECTED} ELSE status END,
             updated_at = NOW()
         WHERE firm_id = {firm_id} AND legal_case_id = {case_id}
           AND (portal_visible = TRUE OR status IN ('draft', 'approved'))"
    )
    .update()
    .await
}

/// Takes the explanations written for the former client out of the portal. A lawyer can approve one again: it then belongs
/// to the new client. The new revision makes an approval form that was already open answer 409.
pub async fn hide_after_client_change(firm_id: i64, case_id: i64) -> laravel::Result<u64> {
    db::query!(
        "UPDATE case_act_explanations
         SET portal_visible = FALSE, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND legal_case_id = {case_id}"
    )
    .update()
    .await
}

/// What was written about a publication for the client of its case never follows it to another case (#519). Call it before
/// the link changes, in the same transaction. A publication that already belongs to `new_case_id` keeps its release. One
/// whose case is gone has no link, but may still hold a summary: that goes too.
///
/// The explanations come first, as in an approval, so an approval at the same moment is either undone here or finds a
/// newer revision.
pub async fn withdraw_moved_publication(firm_id: i64, publication_id: i64, new_case_id: i64) -> laravel::Result<()> {
    db::query!(
        "UPDATE case_act_explanations
         SET portal_visible = FALSE, revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND source_kind = {SOURCE_PUBLICATION} AND source_id = {publication_id}
           AND legal_case_id <> {new_case_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE publications
         SET portal_visible = FALSE, portal_summary_encrypted = NULL, portal_summary_draft_encrypted = NULL,
             portal_summary_approved_by_id = NULL, portal_summary_approved_at = NULL, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {publication_id} AND legal_case_id IS DISTINCT FROM {new_case_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Re-encrypts all 3 encrypted columns still under `APP_PREVIOUS_KEYS` (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut cursor = 0_i64;
        let mut rotated = 0_u64;
        loop {
            let rows = fetch_rotation_batch(tx, cursor).await?;
            if rows.is_empty() {
                break;
            }
            for row in rows {
                cursor = row.id;
                rotated += rotate_single_row(tx, &row).await?;
            }
        }
        Ok(rotated)
    })
    .await
}

async fn fetch_rotation_batch(tx: &mut Transaction<'_>, cursor: i64) -> laravel::Result<Vec<EncryptedTripleRow>> {
    tx.query(
        "SELECT id, firm_id, structured_facts_json_encrypted, draft_text_encrypted, approved_text_encrypted
         FROM case_act_explanations
         WHERE id > $1
         ORDER BY id ASC
         LIMIT 100
         FOR UPDATE",
    )
    .bind(cursor)
    .select_as::<EncryptedTripleRow>()
    .await
}

async fn rotate_single_row(tx: &mut Transaction<'_>, row: &EncryptedTripleRow) -> laravel::Result<u64> {
    let stale = row.structured_facts_json_encrypted.uses_previous_key()
        || row.draft_text_encrypted.uses_previous_key()
        || row
            .approved_text_encrypted
            .as_ref()
            .is_some_and(|v| v.uses_previous_key());
    if !stale {
        return Ok(0);
    }
    let facts_enc = crypt::encrypt_string(row.structured_facts_json_encrypted.as_str())?;
    let draft_enc = crypt::encrypt_string(row.draft_text_encrypted.as_str())?;
    let approved_enc = row
        .approved_text_encrypted
        .as_ref()
        .map(|v| crypt::encrypt_string(v.as_str()))
        .transpose()?;
    tx.query(
        "UPDATE case_act_explanations
         SET structured_facts_json_encrypted = $1,
             draft_text_encrypted = $2,
             approved_text_encrypted = $3,
             updated_at = NOW()
         WHERE firm_id = $4 AND id = $5",
    )
    .bind(facts_enc)
    .bind(draft_enc)
    .bind(approved_enc)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(1)
}

/// Removes explanations linked to an erased contact and clears copied publication summaries.
pub async fn scrub_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<u64> {
    db::transaction(async |tx| {
        clear_contact_publication_summaries_in(tx, firm_id, contact_id).await?;
        tx.query(
            "DELETE FROM case_act_explanations
             WHERE firm_id = $1 AND contact_id = $2",
        )
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await
    })
    .await
}

/// Transaction-scoped scrub for LGPD partial anonymization: hides from portal, clears copied summaries, and scrubs text.
pub async fn scrub_for_contact_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<u64> {
    clear_contact_publication_summaries_in(tx, firm_id, contact_id).await?;
    let scrubbed = crypt::encrypt_string("[removido]")?;
    tx.query(
        "UPDATE case_act_explanations
         SET contact_id = NULL,
             portal_visible = FALSE,
             structured_facts_json_encrypted = $3,
             draft_text_encrypted = $3,
             approved_text_encrypted = NULL,
             guard_rejected_tokens_json = '[]'::jsonb,
             status = 'rejected',
             updated_at = NOW()
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(scrubbed)
    .update()
    .await
}

async fn clear_contact_publication_summaries_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE publications p
         SET portal_visible = FALSE,
             portal_summary_encrypted = NULL,
             portal_summary_approved_by_id = NULL,
             portal_summary_approved_at = NULL,
             updated_at = NOW()
         FROM case_act_explanations e
         WHERE e.firm_id = $1
           AND e.contact_id = $2
           AND e.source_kind = 'publication'
           AND p.firm_id = e.firm_id
           AND p.id = e.source_id
           AND p.legal_case_id = e.legal_case_id",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

/// Moves contact references during CRM contact merge.
pub async fn merge_contact_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    source_contact_id: i64,
    target_contact_id: i64,
) -> laravel::Result<u64> {
    tx.query(
        "UPDATE case_act_explanations
         SET contact_id = $3, updated_at = NOW()
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(source_contact_id)
    .bind(target_contact_id)
    .update()
    .await
}

/// Nullifies staff actor references when a member is removed from the firm.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64) -> laravel::Result<u64> {
    db::query!(
        "UPDATE case_act_explanations
         SET generated_by_user_id = CASE WHEN generated_by_user_id = {user_id} THEN NULL ELSE generated_by_user_id END,
             approved_by_user_id = CASE WHEN approved_by_user_id = {user_id} THEN NULL ELSE approved_by_user_id END,
             rejected_by_user_id = CASE WHEN rejected_by_user_id = {user_id} THEN NULL ELSE rejected_by_user_id END,
             updated_at = NOW()
         WHERE firm_id = {firm_id}
           AND (generated_by_user_id = {user_id} OR approved_by_user_id = {user_id} OR rejected_by_user_id = {user_id})"
    )
    .update()
    .await
}

/// LGPD data-subject portability export: the approved explanations of `normal` cases, and those of any other case that
/// the client can read in the portal now (`LegalCase::released_to_client`). Never those of a case in secrecy.
pub async fn export_for_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedCaseActExplanation>> {
    let released = LegalCase::ids_released_to_client(firm_id, contact_id).await?;
    let rows = db::query!(
        "SELECT e.id, e.legal_case_id, e.source_kind, e.act_kind, e.act_date, e.status,
                e.approved_text_encrypted, e.portal_visible, c.confidentiality_level,
                EXTRACT(EPOCH FROM e.approved_at)::bigint AS approved_at
         FROM case_act_explanations e
         JOIN legal_cases c ON c.firm_id = e.firm_id AND c.id = e.legal_case_id
         WHERE e.firm_id = {firm_id}
           AND e.contact_id = {contact_id}
           AND e.status IN ('approved', 'sent')
           AND e.approved_text_encrypted IS NOT NULL
           AND c.is_sealed = FALSE
           AND c.strict_seal = FALSE
         ORDER BY e.id ASC"
    )
    .select_as::<ExportRow>()
    .await?;

    Ok(rows
        .into_iter()
        .filter(|r| {
            r.confidentiality_level == LEVEL_NORMAL || (r.portal_visible && released.contains(&r.legal_case_id))
        })
        .map(ExportedCaseActExplanation::from)
        .collect())
}
