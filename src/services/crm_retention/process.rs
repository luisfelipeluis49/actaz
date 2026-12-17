use laravel::db::{Transaction, query};
use laravel::time::civil::Date;

use crate::services::crm_funnel;

use super::Basis;
use super::conflict::{audit, keep_client_conflict, keep_conflict};

pub(super) async fn lock_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    crm_funnel::lock_funnel(tx, firm_id).await?;
    Ok(tx
        .query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?
        .is_some())
}

pub(super) async fn lock_linked_cases(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    // A case edit can hold a case lock before changing its contact. Defer the contact if that edit is active.
    Ok(query!(
        "SELECT count(*) = (
             SELECT count(*) FROM legal_cases WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         )
         FROM (
             SELECT id FROM legal_cases WHERE firm_id = {firm_id} AND contact_id = {contact_id}
             ORDER BY id FOR SHARE SKIP LOCKED
         ) locked"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

pub(super) async fn process(
    firm_id: i64,
    contact_id: i64,
    today: Date,
    basis: Basis,
    actor_id: Option<i64>,
) -> laravel::Result<()> {
    let previous = enable_erasure().await?;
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

    let client = matches!(basis, Basis::ClientClosed);
    let kept = if client {
        keep_client_conflict(firm_id, contact_id, today).await?
    } else {
        keep_conflict(firm_id, contact_id, today).await?
    };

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

    // These rows feed the conversion reports, which add the live opportunities for the same dimensions
    // (`crm_reports::summary`, ADR 0033).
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
    query!(
        "UPDATE collection_outbox SET status = 'cancelado'
        WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND status = 'pendente'"
    )
    .update()
    .await?;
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
    query!("DELETE FROM opportunities WHERE firm_id = {firm_id} AND contact_id = {contact_id}")
        .delete()
        .await?;
    crate::services::document_validation::scrub_for_contact(firm_id, contact_id, !client, "[eliminado]").await?;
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
    query!(
        "UPDATE data_subject_requests
         SET export_status = CASE WHEN export_status IN ('pending', 'processing', 'ready') THEN 'expired' ELSE export_status END,
             export_vault_document_id = NULL,
             updated_at = now()
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .update()
    .await?;
    // A document under a legal hold (#65), or whose retention period has not ended, survives the purge: only its link
    // to the lead is cut, like a document with a retention obligation.
    let erased_vault_paths = if !client {
        let version_paths = query!(
            "SELECT v.storage_path
             FROM vault_document_versions v
             JOIN vault_documents d ON d.firm_id = v.firm_id AND d.id = v.document_id
             WHERE d.firm_id = {firm_id} AND d.contact_id = {contact_id}
               AND NOT (d.retention_obligation OR d.legal_hold OR COALESCE(d.retention_ends_on >= (now() AT TIME ZONE 'America/Sao_Paulo')::date, FALSE)) AND v.erased_at IS NULL
             FOR UPDATE OF v"
        )
        .select_as::<(Option<String>,)>()
        .await?;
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
        let mut doc_paths = query!(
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
        .await?;
        doc_paths.extend(version_paths);
        doc_paths
    } else {
        Vec::new()
    };

    let action = if client {
        query!(
            "UPDATE contacts SET name = 'Cliente anonimizado', email = NULL, phone = NULL, subject = NULL,
                 description = NULL, privacy_acknowledged_at = NULL, legal_basis = NULL,
                 anonymized_at = now() AT TIME ZONE 'UTC', updated_at = now() AT TIME ZONE 'UTC'
             WHERE firm_id = {firm_id} AND id = {contact_id}"
        )
        .update()
        .await?;
        "crm.contact.anonymized"
    } else {
        query!("DELETE FROM contacts WHERE firm_id = {firm_id} AND id = {contact_id}")
            .delete()
            .await?;
        "crm.contact.erased"
    };
    restore_erasure(previous).await?;
    for (maybe_path,) in erased_vault_paths {
        if let Some(path) = maybe_path {
            let _ = crate::services::vault::discard_object(&path).await;
        }
    }
    audit(firm_id, contact_id, actor_id, action, basis, kept).await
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
