use laravel::db::query;
use laravel::time::civil::Date;

use super::Basis;
use super::conflict::{audit, keep_client_conflict, keep_conflict};

pub(super) async fn process(
    firm_id: i64,
    contact_id: i64,
    today: Date,
    basis: Basis,
    actor_id: Option<i64>,
) -> laravel::Result<()> {
    let previous = enable_erasure().await?;
    lock_contact_rows(firm_id, contact_id).await?;
    let client = matches!(basis, Basis::ClientClosed);
    let kept = if client {
        keep_client_conflict(firm_id, contact_id, today).await?
    } else {
        keep_conflict(firm_id, contact_id, today).await?
    };
    close_opportunities(firm_id, contact_id, basis).await?;
    record_funnel_aggregates(firm_id, contact_id).await?;
    erase_interactions_and_entry_links(firm_id, contact_id).await?;
    detach_billing(firm_id, contact_id).await?;
    erase_consents_and_opportunities(firm_id, contact_id).await?;
    scrub_related_modules(firm_id, contact_id, client).await?;
    expire_exports(firm_id, contact_id).await?;
    let erased_vault_paths = if client {
        Vec::new()
    } else {
        unlink_vault_documents(firm_id, contact_id).await?
    };
    let action = remove_contact(firm_id, contact_id, client).await?;
    restore_erasure(previous).await?;
    for path in erased_vault_paths.into_iter().filter_map(|(path,)| path) {
        let _ = crate::services::vault::discard_object(&path).await;
    }
    audit(firm_id, contact_id, actor_id, action, basis, kept).await
}

async fn lock_contact_rows(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!(
        "SELECT m.id FROM firm_user m WHERE m.firm_id = {firm_id} AND EXISTS (
             SELECT 1 FROM opportunities o WHERE o.firm_id = m.firm_id AND o.contact_id = {contact_id}
                 AND o.responsible_member_id = m.id
         ) ORDER BY m.id FOR UPDATE"
    )
    .select()
    .await?;
    query!(
        "SELECT id FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id} ORDER BY id FOR UPDATE"
    )
    .select()
    .await?;
    query!("SELECT id FROM follow_ups WHERE firm_id = {firm_id} AND contact_id = {contact_id} ORDER BY id FOR UPDATE")
        .select()
        .await?;
    Ok(())
}

async fn close_opportunities(firm_id: i64, contact_id: i64, basis: Basis) -> laravel::Result<()> {
    let loss_reason = if matches!(basis, Basis::NoReply) {
        "sem_retorno"
    } else {
        "outro"
    };
    query!(
        "UPDATE opportunities o SET status = 'lost', stage_id = s.id, lost_at = now(), loss_reason = {loss_reason}
         FROM funnel_stages s WHERE s.firm_id = {firm_id} AND s.kind = 'lost'
           AND o.firm_id = s.firm_id AND o.contact_id = {contact_id} AND o.status = 'open'"
    )
    .update()
    .await?;
    Ok(())
}

/// These rows feed the conversion reports, which add the live opportunities for the same dimensions
/// (`crm_reports::summary`, ADR 0033).
async fn record_funnel_aggregates(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!(
        "INSERT INTO crm_funnel_aggregates
             (firm_id, period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id, count)
         SELECT o.firm_id, date_trunc('month', o.created_at AT TIME ZONE 'America/Sao_Paulo')::date,
                o.practice_area, c.source, o.status, o.loss_reason, o.responsible_member_id, count(*)
         FROM opportunities o JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id}
         GROUP BY 1, 2, 3, 4, 5, 6, 7
         ON CONFLICT (firm_id, period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id)
         DO UPDATE SET count = crm_funnel_aggregates.count + EXCLUDED.count"
    ).insert().await?;
    Ok(())
}

async fn erase_interactions_and_entry_links(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    // TODO(#59): Delete Vault files tied to the contact or its opportunities.
    query!("DELETE FROM contact_interactions WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    // Financial movements are retained under LGPD art. 16, I and finance rule 23; only the CRM link is erased.
    query!(
        "DELETE FROM finance_entry_links WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND legal_case_id IS NULL"
    )
    .delete()
    .await?;
    query!("UPDATE finance_entry_links SET contact_id = NULL WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .update()
        .await?;
    Ok(())
}

async fn detach_billing(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    crate::services::finance_collection::cancel_contact_outbox_on_erasure(firm_id, contact_id).await?;
    query!(
        "UPDATE collection_reminders r SET active = false FROM finance_title_links l
        WHERE r.firm_id = l.firm_id AND r.title_id = l.title_id
          AND l.firm_id = {firm_id} AND l.contact_id = {contact_id} AND r.active = true"
    )
    .update()
    .await?;
    query!("DELETE FROM finance_title_links WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND legal_case_id IS NULL")
        .delete()
        .await?;
    query!("UPDATE finance_title_links SET contact_id = NULL WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .update()
        .await?;
    query!("UPDATE finance_charges SET contact_id=NULL,payer_name_encrypted=NULL,payer_document_encrypted=NULL,updated_at=now() WHERE firm_id={firm_id} AND contact_id={contact_id}")
        .update()
        .await?;
    query!("DELETE FROM finance_contact_documents WHERE firm_id={firm_id} AND contact_id={contact_id}")
        .delete()
        .await?;
    crate::services::nfse::scrub_contact_on_erasure(firm_id, contact_id).await?;
    crate::services::contact_match_keys::clear_for_contact_db(firm_id, contact_id).await?;
    Ok(())
}

async fn erase_consents_and_opportunities(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!("DELETE FROM contact_consents WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    query!("DELETE FROM follow_ups WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    query!(
        "DELETE FROM conflict_clearances c USING opportunities o
         WHERE c.firm_id = {firm_id} AND o.firm_id = c.firm_id AND c.opportunity_id = o.id
           AND o.contact_id = {contact_id}"
    )
    .delete()
    .await?;
    // The reason of a clearance may name the person. Without it the case counts as not checked.
    query!(
        "DELETE FROM conflict_clearances c USING legal_cases l
         WHERE c.firm_id = {firm_id} AND l.firm_id = c.firm_id AND c.legal_case_id = l.id
           AND l.contact_id = {contact_id}"
    )
    .delete()
    .await?;
    query!("UPDATE legal_cases SET conflict_status = NULL WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .update()
        .await?;
    query!("DELETE FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    Ok(())
}

async fn scrub_related_modules(firm_id: i64, contact_id: i64, client: bool) -> laravel::Result<()> {
    crate::services::document_validation::scrub_for_contact(firm_id, contact_id, !client, "[eliminado]").await?;
    // Assistant runs that read or proposed something about the contact (#393).
    Box::pin(crate::services::agent_runtime::scrub_runs_for_source(
        firm_id,
        crate::models::agent_runtime::SOURCE_CONTACT,
        contact_id,
        "[eliminado]",
    ))
    .await?;
    Box::pin(crate::services::portal::scrub_for_contact(
        firm_id,
        contact_id,
        !client,
        "[eliminado]",
    ))
    .await?;
    Box::pin(crate::services::whatsapp::retention::scrub_for_contact(
        firm_id,
        contact_id,
        !client,
        "[eliminado]",
    ))
    .await?;
    crate::services::channel_capture::scrub_for_contact(firm_id, contact_id).await?;
    crate::services::publications::watchlist::lifecycle::erase_for_contact(firm_id, contact_id).await?;
    crate::services::case_act_explanations::scrub_for_contact(firm_id, contact_id).await?;
    Box::pin(crate::services::agent_runtime::scrub_runs_for_contact(
        firm_id,
        contact_id,
        "[eliminado]",
    ))
    .await?;
    Ok(())
}

async fn expire_exports(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    query!(
        "UPDATE data_subject_requests
         SET export_status = CASE WHEN export_status IN ('pending', 'processing', 'ready') THEN 'expired' ELSE export_status END,
             export_vault_document_id = NULL,
             updated_at = now()
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// A document under a legal hold (#65), or whose retention period has not ended, survives the purge: only its link
/// to the lead is cut, like a document with a retention obligation.
async fn unlink_vault_documents(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<(Option<String>,)>> {
    let version_paths = select_version_paths(firm_id, contact_id).await?;
    erase_versions(firm_id, contact_id).await?;
    let mut doc_paths = unlink_documents(firm_id, contact_id).await?;
    doc_paths.extend(version_paths);
    Ok(doc_paths)
}

async fn select_version_paths(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<(Option<String>,)>> {
    query!(
            "SELECT v.storage_path
             FROM vault_document_versions v
             JOIN vault_documents d ON d.firm_id = v.firm_id AND d.id = v.document_id
             WHERE d.firm_id = {firm_id} AND d.contact_id = {contact_id}
               AND NOT (d.retention_obligation OR d.legal_hold OR COALESCE(d.retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) AND v.erased_at IS NULL
             FOR UPDATE OF v"
        )
        .select_as::<(Option<String>,)>()
        .await
}

async fn erase_versions(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let prev_erasure = query!("SELECT current_setting('actaz.erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    query!("SELECT set_config('actaz.erasure', 'on', true)")
        .statement()
        .await?;
    query!(
            "UPDATE vault_document_versions v
             SET data_key_encrypted = '',
                 change_note_encrypted = NULL,
                 storage_path = 'erased/versions/' || v.firm_id::text || '/' || v.id::text,
                 erased_at = now()
             FROM vault_documents d
             WHERE v.firm_id = d.firm_id AND v.document_id = d.id
               AND d.firm_id = {firm_id} AND d.contact_id = {contact_id}
               AND NOT (d.retention_obligation OR d.legal_hold OR COALESCE(d.retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) AND v.erased_at IS NULL"
        )
        .update()
        .await?;
    query!("SELECT set_config('actaz.erasure', {prev_erasure}, true)")
        .statement()
        .await?;
    Ok(())
}

async fn unlink_documents(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<(Option<String>,)>> {
    query!(
            "UPDATE vault_documents
             SET contact_id = NULL,
                 title_encrypted = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN '' ELSE title_encrypted END,
                 data_key_encrypted = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN '' ELSE data_key_encrypted END,
                 digitized_by_name_encrypted = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN NULL ELSE digitized_by_name_encrypted END,
                 digitization_process_encrypted = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN NULL ELSE digitization_process_encrypted END,
                 legal_hold_reason_encrypted = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN NULL ELSE legal_hold_reason_encrypted END,
                 lifecycle_state = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN 'descartado' ELSE lifecycle_state END,
                 deleted_at = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN COALESCE(deleted_at, now()) ELSE deleted_at END,
                 erased_at = CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN COALESCE(erased_at, now()) ELSE erased_at END,
                 updated_at = now()
             WHERE firm_id = {firm_id} AND contact_id = {contact_id}
             RETURNING CASE WHEN NOT (retention_obligation OR legal_hold OR COALESCE(retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) THEN storage_path ELSE NULL END"
        )
        .select_as::<(Option<String>,)>()
        .await
}

/// Anonymizes a client or deletes a lead; returns the audit action.
async fn remove_contact(firm_id: i64, contact_id: i64, client: bool) -> laravel::Result<&'static str> {
    crate::services::contact_match_keys::clear_for_contact_db(firm_id, contact_id).await?;
    if client {
        query!(
            "UPDATE contacts SET name = 'Cliente anonimizado', email = NULL, phone = NULL, subject = NULL,
                 description = NULL, contact_person = NULL, tax_document_encrypted = NULL, is_simples_nacional = NULL, privacy_acknowledged_at = NULL, legal_basis = NULL,
                 anonymized_at = now() AT TIME ZONE 'UTC', updated_at = now() AT TIME ZONE 'UTC'
             WHERE firm_id = {firm_id} AND id = {contact_id}"
        )
        .update()
        .await?;
        return Ok("crm.contact.anonymized");
    }
    query!("DELETE FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
        .delete()
        .await?;
    Ok("crm.contact.erased")
}

pub(super) async fn enable_erasure() -> laravel::Result<String> {
    let previous = query!("SELECT current_setting('actaz.crm_erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    query!("SET LOCAL actaz.crm_erasure = 'on'").statement().await?;
    Ok(previous)
}

pub(super) async fn restore_erasure(previous: String) -> laravel::Result<()> {
    query!("SELECT set_config('actaz.crm_erasure', {previous}, true)")
        .select_one()
        .await?;
    Ok(())
}
