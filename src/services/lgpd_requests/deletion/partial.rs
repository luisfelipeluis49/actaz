//! What a partial anonymization removes from a contact whose records have to stay (ADR 0063 §4).

use laravel::db::Transaction;
use laravel::time::Timestamp;

use super::ActiveMarketingConsentRow;
use crate::models::record_activity;
use crate::services::channel_capture;
use crate::services::lgpd_requests::{enable_crm_erasure_in, restore_crm_erasure_in};

pub(super) async fn partial_anonymize_contact_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
) -> laravel::Result<()> {
    let previous = enable_crm_erasure_in(tx).await?;
    let now = laravel::now().timestamp();

    scrub_portal_access_in(tx, firm_id, contact_id, now).await?;
    scrub_assistant_reads_in(tx, firm_id, contact_id).await?;
    channel_capture::scrub_for_contact_in(tx, firm_id, contact_id).await?;
    channel_capture::mirror_whatsapp_opt_out_tx(tx, firm_id, contact_id, "staff", Some(actor_user_id), now).await?;
    revoke_marketing_consents_in(tx, firm_id, contact_id, actor_user_id, now).await?;

    // Electronic signatures (#67, ADR 0068), watchlists (#217), case-act explanations (#220) and assistant runs (#393).
    scrub_law_contact_records_in(tx, firm_id, contact_id).await?;

    // Expiration and obligation alerts (#68, ADR 0067): the titles, notes and event reasons of this contact's
    // obligations are scrubbed and the link is cut; the obligation rows stay for the firm's own records.
    let scrubbed = laravel::crypt::encrypt_string("[removido]")?;
    scrub_obligation_events_in(tx, firm_id, contact_id).await?;
    scrub_generated_drafts_in(tx, firm_id, contact_id).await?;
    scrub_obligations_in(tx, firm_id, contact_id, scrubbed).await?;
    scrub_contact_triage_in(tx, firm_id, contact_id).await?;

    restore_crm_erasure_in(tx, &previous).await?;

    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "crm.contact.partial_anonymization",
        Some("contact"),
        Some(contact_id),
        serde_json::json!({ "basis": "lgpd_partial_anonymization" }),
    )
    .await?;

    Ok(())
}

/// Assistant runs that read or proposed something about the contact (#393).
async fn scrub_assistant_reads_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let source = crate::models::agent_runtime::SOURCE_CONTACT;
    Box::pin(crate::services::agent_runtime::scrub_runs_for_source_in(
        tx,
        firm_id,
        source,
        contact_id,
        "[removido]",
    ))
    .await
}

async fn scrub_law_contact_records_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    crate::services::signing::scrub_contact_in(tx, firm_id, contact_id).await?;
    crate::services::publications::watchlist::lifecycle::erase_for_contact_in(tx, firm_id, contact_id).await?;
    crate::services::case_act_explanations::scrub_for_contact_in(tx, firm_id, contact_id).await?;
    Box::pin(crate::services::agent_runtime::scrub_runs_for_contact_in(
        tx,
        firm_id,
        contact_id,
        "[removido]",
    ))
    .await?;
    Ok(())
}

// Revoke portal sessions & login tokens and delete the e-mails to the client, without wiping audit log history.
async fn scrub_portal_access_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE portal_sessions
         SET revoked_at = COALESCE(revoked_at, $1),
             ip_address_encrypted = NULL,
             user_agent_encrypted = NULL,
             updated_at = $1
         WHERE firm_id = $2 AND contact_id = $3",
    )
    .bind(now)
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;

    tx.query("DELETE FROM portal_login_tokens WHERE firm_id = $1 AND contact_id = $2")
        .bind(firm_id)
        .bind(contact_id)
        .delete()
        .await?;
    crate::services::mail_outbox::erase_for_contact(firm_id, contact_id).await?;
    Ok(())
}

// Revoke active marketing consents (e.g. newsletter) while preserving the consent proof rows.
async fn revoke_marketing_consents_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    now: Timestamp,
) -> laravel::Result<()> {
    let active_marketing = tx
        .query(
            "SELECT DISTINCT ON (purpose, authorized_address)
                    id, purpose, authorized_address, text_version, text_hash
             FROM contact_consents
             WHERE firm_id = $1 AND contact_id = $2
               AND purpose = 'newsletter'
               AND status = 'active'
             ORDER BY purpose, authorized_address, id DESC",
        )
        .bind(firm_id)
        .bind(contact_id)
        .select_as::<ActiveMarketingConsentRow>()
        .await?;

    for grant in active_marketing {
        insert_revoked_copy_in(tx, firm_id, contact_id, actor_user_id, now, &grant).await?;
    }
    Ok(())
}

/// Inserts the revoked copy of an active grant, keeping the original consent proof row.
async fn insert_revoked_copy_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_user_id: i64,
    now: Timestamp,
    grant: &ActiveMarketingConsentRow,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO contact_consents
         (firm_id, contact_id, purpose, status, authorized_address, text_version, text_hash,
          recorded_at, channel, recorded_by_id, revoked_at, grant_id)
         VALUES ($1, $2, $3, 'revoked', $4, $5, $6, $7, 'staff', $8, $7, $9)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(&grant.purpose)
    .bind(&grant.authorized_address)
    .bind(&grant.text_version)
    .bind(&grant.text_hash)
    .bind(now)
    .bind(actor_user_id)
    .bind(grant.id)
    .insert()
    .await?;
    Ok(())
}

async fn scrub_obligation_events_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_obligation_events SET reason_encrypted = NULL
         WHERE firm_id = $1 AND obligation_id IN (SELECT id FROM document_obligations WHERE firm_id = $1 AND contact_id = $2)",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

// Merge-field values stored with generated drafts identify the client: scrub them, keep the generation record.
async fn scrub_generated_drafts_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_generations
         SET values_encrypted = NULL, scrubbed_at = now()
         WHERE firm_id = $1 AND contact_id = $2 AND values_encrypted IS NOT NULL",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}

async fn scrub_obligations_in(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    contact_id: i64,
    scrubbed: String,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE document_obligations SET title_encrypted = $3, notes_encrypted = NULL, contact_id = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND contact_id = $2",
    )
    .bind(firm_id)
    .bind(contact_id)
    .bind(scrubbed)
    .update()
    .await?;
    Ok(())
}

// Scrub optional triage description if not needed, keeping identification for ongoing proceedings.
async fn scrub_contact_triage_in(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    tx.query(
        "UPDATE contacts
         SET subject = NULL, description = NULL, updated_at = now() AT TIME ZONE 'UTC'
         WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL",
    )
    .bind(firm_id)
    .bind(contact_id)
    .update()
    .await?;
    Ok(())
}
