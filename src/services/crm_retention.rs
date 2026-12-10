use laravel::crypt::{self, Encrypted};
use laravel::db::{self, AnyTransaction, query};
use laravel::time::civil::Date;
use serde_json::json;

use crate::models::{Firm, record_activity};
use crate::services::{crm_conflicts, crm_funnel, retention};
use crate::support::civil_periods::{add_months_cc132, add_years_cc132};

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    LostLead,
    NoReply,
    ClientClosed,
    ErasureRequest,
}

impl Basis {
    fn label(self) -> &'static str {
        match self {
            Self::LostLead => "lost_lead",
            Self::NoReply => "no_reply",
            Self::ClientClosed => "client_closed",
            Self::ErasureRequest => "erasure_request",
        }
    }
}

#[derive(db::FromRow)]
struct State {
    client: bool,
    open: bool,
    lost_on: Option<Date>,
    last_activity: Option<Date>,
    closed_on: Option<Date>,
    linked: bool,
    anonymized: bool,
    client_fund_balance_outstanding: bool,
    finance_obligation_live: bool,
    finance_retention_until: Option<Date>,
}

#[derive(serde::Serialize)]
pub struct Due {
    basis: Basis,
    on: Date,
}

impl State {
    fn due(&self) -> Option<Due> {
        if self.anonymized || self.finance_obligation_live || self.client_fund_balance_outstanding {
            return None;
        }
        let (basis, default_on) = if self.client {
            if self.open || self.closed_on.is_none() {
                return None;
            }
            (Basis::ClientClosed, self.finance_retention_until?)
        } else if self.linked {
            // A lead linked to Law or Domicílio cannot be deleted without modifying M1 records.
            return None;
        } else if self.open {
            (Basis::NoReply, add_months_cc132(self.last_activity?, 6))
        } else {
            (Basis::LostLead, add_months_cc132(self.lost_on?, 6))
        };
        let on = self
            .finance_retention_until
            .map_or(default_on, |date| date.max(default_on));
        Some(Due { basis, on })
    }
}

async fn state(firm_id: i64, contact_id: i64) -> laravel::Result<Option<State>> {
    let final_statuses = retention::FINAL_STATUSES;
    query!(
        "SELECT c.anonymized_at IS NOT NULL AS anonymized,
                (c.contact_type = 'client' OR COALESCE(o.won, false)) AS client,
                COALESCE(o.open, false) AS open, o.lost_on,
                GREATEST((c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date,
                         i.last_on) AS last_activity,
                l.closed_on,
                (l.linked OR EXISTS (SELECT 1 FROM domicilio_clients d
                    WHERE d.firm_id = c.firm_id AND d.contact_id = c.id)) AS linked
                ,(
                    COALESCE((SELECT sum(r.gross_cents) FROM client_fund_receipts r
                        WHERE r.firm_id=c.firm_id AND r.contact_id=c.id
                          AND NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)),0)
                    -COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
                        JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                        WHERE s.firm_id=c.firm_id AND s.contact_id=c.id
                          AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0)
                ) <> 0 AS client_fund_balance_outstanding,
                (EXISTS(SELECT 1 FROM finance_titles t JOIN finance_title_links tl ON tl.firm_id=t.firm_id AND tl.title_id=t.id
                    LEFT JOIN legal_cases title_case ON title_case.firm_id=tl.firm_id AND title_case.id=tl.legal_case_id
                    WHERE tl.firm_id=c.firm_id AND (tl.contact_id=c.id OR title_case.contact_id=c.id)
                      AND t.status IN ('aberto','parcial'))
                 OR EXISTS(SELECT 1 FROM finance_charges ch JOIN finance_title_links tl ON tl.firm_id=ch.firm_id AND tl.title_id=ch.title_id
                    LEFT JOIN legal_cases charge_case ON charge_case.firm_id=tl.firm_id AND charge_case.id=tl.legal_case_id
                    WHERE tl.firm_id=c.firm_id AND (tl.contact_id=c.id OR charge_case.contact_id=c.id)
                      AND ch.status NOT IN ('recebido','cancelado','refundado','pago_apos_cancelamento','pago_simulado'))
                 OR EXISTS(SELECT 1 FROM case_fee_events e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                    WHERE e.firm_id=c.firm_id AND (e.client_contact_id=c.id OR lc.contact_id=c.id OR e.opposing_contact_id=c.id)
                      AND e.stage NOT IN ('receita_realizada','cancelado'))) AS finance_obligation_live,
                finance_document_retention_until(c.firm_id,c.id,NULL) AS finance_retention_until
         FROM contacts c
         CROSS JOIN LATERAL (
             SELECT bool_or(status = 'won') AS won, bool_or(status = 'open') AS open,
                    max((lost_at AT TIME ZONE 'America/Sao_Paulo')::date) AS lost_on
             FROM opportunities WHERE firm_id = c.firm_id AND contact_id = c.id
         ) o
         CROSS JOIN LATERAL (
             SELECT max((occurred_at AT TIME ZONE 'America/Sao_Paulo')::date) AS last_on
             FROM contact_interactions WHERE firm_id = c.firm_id AND contact_id = c.id
         ) i
         CROSS JOIN LATERAL (
             SELECT count(*) > 0 AS linked,
                    CASE WHEN bool_and(status IN ({...final_statuses}) AND closed_on IS NOT NULL)
                         THEN max(closed_on) END AS closed_on
             FROM legal_cases WHERE firm_id = c.firm_id AND contact_id = c.id
         ) l
         WHERE c.firm_id = {firm_id} AND c.id = {contact_id}"
    )
    .select_one_as()
    .await
}

pub(super) async fn is_client(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    Ok(state(firm_id, contact_id).await?.is_some_and(|state| state.client))
}

pub async fn due(firm_id: i64, contact_id: i64) -> laravel::Result<Option<Due>> {
    Ok(state(firm_id, contact_id).await?.and_then(|state| state.due()))
}

pub async fn request_erasure(firm_id: i64, contact_id: i64, actor_id: i64) -> laravel::Result<bool> {
    db::transaction(async |tx| request_erasure_in(tx, firm_id, contact_id, actor_id).await).await
}

/// Transaction-scoped variant of [`request_erasure`] so callers can combine it atomically with other updates.
pub async fn request_erasure_in(
    tx: &mut AnyTransaction<'_>,
    firm_id: i64,
    contact_id: i64,
    actor_id: i64,
) -> laravel::Result<bool> {
    let today = retention::today()?;
    if !lock_contact(tx, firm_id, contact_id).await? {
        return Err(laravel::abort(404));
    }
    let state = state(firm_id, contact_id).await?.ok_or_else(|| laravel::abort(404))?;
    if state.client
        || state.linked
        || state.anonymized
        || state.finance_obligation_live
        || state.client_fund_balance_outstanding
        || state.finance_retention_until.is_some_and(|date| today < date)
    {
        audit(
            firm_id,
            contact_id,
            Some(actor_id),
            "crm.contact.erasure_refused",
            Basis::ErasureRequest,
            false,
        )
        .await?;
        return Ok(false);
    }
    process(firm_id, contact_id, today, Basis::ErasureRequest, Some(actor_id)).await?;
    Ok(true)
}

pub async fn sweep(today: Date) -> laravel::Result<u64> {
    let mut lock = db::default_connection()?.outside_transaction().begin().await?;
    let acquired = lock
        .query("SELECT pg_try_advisory_xact_lock($1)")
        .bind(1_130_001_i64)
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    let mut changed = 0;
    if acquired {
        for firm in Firm::query().order_by(Firm::id.asc()).get().await? {
            changed += sweep_firm(firm.id, today).await?;
        }
    }
    lock.commit().await?;
    Ok(changed)
}

pub async fn sweep_firm(firm_id: i64, today: Date) -> laravel::Result<u64> {
    let mut cursor = 0;
    let mut changed = 0;
    loop {
        let ids = query!(
            "SELECT id FROM contacts WHERE firm_id = {firm_id} AND id > {cursor}
             AND anonymized_at IS NULL ORDER BY id LIMIT 100"
        )
        .select_as::<(i64,)>()
        .await?;
        if ids.is_empty() {
            break;
        }
        for (contact_id,) in ids {
            cursor = contact_id;
            if !due(firm_id, contact_id).await?.is_some_and(|due| today >= due.on) {
                continue;
            }
            changed += db::transaction(async |tx| {
                if lock_contact(tx, firm_id, contact_id).await?
                    && lock_linked_cases(firm_id, contact_id).await?
                    && let Some(due) = due(firm_id, contact_id).await?
                    && today >= due.on
                {
                    process(firm_id, contact_id, today, due.basis, None).await?;
                    return Ok(1_u64);
                }
                Ok(0)
            })
            .await?;
        }
    }
    db::transaction(async |_| {
        let previous = enable_erasure().await?;
        query!(
            "DELETE FROM crm_conflict_records WHERE firm_id = {firm_id} AND kind = 'ex_lead' AND purge_on <= {today}"
        )
        .delete()
        .await?;
        restore_erasure(previous).await
    })
    .await?;
    Ok(changed)
}

async fn lock_contact(tx: &mut AnyTransaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    crm_funnel::lock_funnel(tx, firm_id).await?;
    Ok(tx
        .query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 FOR UPDATE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?
        .is_some())
}

async fn lock_linked_cases(firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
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

async fn process(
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

async fn enable_erasure() -> laravel::Result<String> {
    let previous = query!("SELECT current_setting('actaz.crm_erasure', true)")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .unwrap_or_default();
    query!("SET LOCAL actaz.crm_erasure = 'on'").statement().await?;
    Ok(previous)
}

async fn restore_erasure(previous: String) -> laravel::Result<()> {
    query!("SELECT set_config('actaz.crm_erasure', {previous}, true)")
        .select_one()
        .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct Party {
    name: String,
    name_key: String,
    document: Option<Encrypted<String>>,
}

struct ConflictRecordInput<'a> {
    firm_id: i64,
    name: &'a str,
    document: Option<&'a str>,
    triage_date: Date,
    erased_on: Date,
    purge_on: Option<Date>,
    kind: &'a str,
    parties: &'a [Party],
    engagement_years: Option<(i32, i32)>,
}

async fn keep_conflict(firm_id: i64, contact_id: i64, today: Date) -> laravel::Result<bool> {
    let parties = query!(
        "SELECT p.name, p.name_key, p.document FROM opportunity_opposing_parties p
         JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id} ORDER BY p.id"
    )
    .select_as::<Party>()
    .await?;
    if parties.is_empty()
        && !query!(
            "SELECT EXISTS (SELECT 1 FROM proposals p JOIN opportunities o
         ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id} AND p.issuance IS NOT NULL)"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
    {
        return Ok(false);
    }
    let (name, triage_date, document) = query!(
        "SELECT c.name, COALESCE((c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date, {today}),
                (SELECT min(d.cnpj) FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id)
         FROM contacts c WHERE c.firm_id = {firm_id} AND c.id = {contact_id}"
    )
    .select_one_as::<(String, Date, Option<String>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let purge_on = add_years_cc132(today, 5);
    save_conflict_record(ConflictRecordInput {
        firm_id,
        name: &name,
        document: document.as_deref(),
        triage_date,
        erased_on: today,
        purge_on: Some(purge_on),
        kind: "ex_lead",
        parties: &parties,
        engagement_years: None,
    })
    .await?;
    Ok(true)
}

async fn keep_client_conflict(firm_id: i64, contact_id: i64, today: Date) -> laravel::Result<bool> {
    let has_opposing_party = query!(
        "SELECT EXISTS (
             SELECT 1 FROM opportunity_opposing_parties p
             JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
             WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id}
         )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    let has_linked_case =
        query!("SELECT EXISTS (SELECT 1 FROM legal_cases WHERE firm_id = {firm_id} AND contact_id = {contact_id})")
            .scalar::<bool>()
            .await?;
    if !has_opposing_party && !has_linked_case.unwrap_or(false) {
        return Ok(false);
    }

    let (name, triage_date, document, start_year, end_year) = query!(
        "SELECT c.name,
                (c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date,
                (SELECT min(d.cnpj) FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id),
                LEAST(
                    COALESCE((SELECT min(EXTRACT(YEAR FROM l.opened_on)::int)
                              FROM legal_cases l WHERE l.firm_id = c.firm_id AND l.contact_id = c.id), e.end_year),
                    COALESCE((SELECT min(EXTRACT(YEAR FROM l.created_at AT TIME ZONE 'America/Sao_Paulo')::int)
                              FROM legal_cases l WHERE l.firm_id = c.firm_id AND l.contact_id = c.id), e.end_year),
                    COALESCE((SELECT min(EXTRACT(YEAR FROM o.won_at AT TIME ZONE 'America/Sao_Paulo')::int)
                              FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id), e.end_year),
                    COALESCE((SELECT min(EXTRACT(YEAR FROM o.created_at AT TIME ZONE 'America/Sao_Paulo')::int)
                              FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id), e.end_year),
                    EXTRACT(YEAR FROM c.created_at AT TIME ZONE 'America/Sao_Paulo')::int,
                    e.end_year
                ),
                e.end_year
         FROM contacts c
         CROSS JOIN LATERAL (
             SELECT COALESCE(
                 EXTRACT(YEAR FROM (SELECT max(l.closed_on) FROM legal_cases l
                     WHERE l.firm_id = c.firm_id AND l.contact_id = c.id))::int,
                 EXTRACT(YEAR FROM {today})::int
             ) AS end_year
         ) e
         WHERE c.firm_id = {firm_id} AND c.id = {contact_id}"
    )
    .select_one_as::<(String, Date, Option<String>, i32, i32)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let mut parties = query!(
        "SELECT p.name, p.name_key, p.document FROM opportunity_opposing_parties p
         JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id} ORDER BY p.id"
    )
    .select_as::<Party>()
    .await?;
    let case_parties = query!(
        "SELECT opposing_party FROM legal_cases
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND NOT is_sealed
           AND opposing_party IS NOT NULL ORDER BY id"
    )
    .select_as::<(String,)>()
    .await?;
    for (name,) in case_parties {
        if !name.trim().is_empty() {
            parties.push(Party {
                name_key: crm_conflicts::normalize_name(&name),
                name,
                document: None,
            });
        }
    }
    save_conflict_record(ConflictRecordInput {
        firm_id,
        name: &name,
        document: document.as_deref(),
        triage_date,
        erased_on: today,
        purge_on: None,
        kind: "ex_cliente",
        parties: &parties,
        engagement_years: Some((start_year, end_year)),
    })
    .await?;
    Ok(true)
}

async fn save_conflict_record(input: ConflictRecordInput<'_>) -> laravel::Result<()> {
    let ConflictRecordInput {
        firm_id,
        name,
        document,
        triage_date,
        erased_on,
        purge_on,
        kind,
        parties,
        engagement_years,
    } = input;
    let subject_name = crypt::encrypt_string(name)?;
    let (subject_document, subject_document_index) = protect_document(firm_id, document)?;
    let opposing_parties = parties
        .iter()
        .map(|party| {
            let (document, document_index) = protect_document(firm_id, party.document.as_deref().map(String::as_str))?;
            Ok(json!({"name_key": party.name_key, "document": document, "document_index": document_index}))
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    let opposing_parties = json!(opposing_parties);
    let names =
        serde_json::to_string(&parties.iter().map(|p| &p.name).collect::<Vec<_>>()).expect("strings serialize as JSON");
    let opposing_party_names = crypt::encrypt_string(&names)?;
    let (engagement_start_year, engagement_end_year) = engagement_years.unzip();
    query!(
        "INSERT INTO crm_conflict_records
         (firm_id, subject_name, subject_document, subject_document_index, opposing_parties, opposing_party_names,
          triage_date, erased_on, purge_on, kind, engagement_start_year, engagement_end_year)
         VALUES ({firm_id}, {subject_name}, {subject_document}, {subject_document_index}, {opposing_parties}, {opposing_party_names},
                 {triage_date}, {erased_on}, {purge_on}, {kind}, {engagement_start_year}, {engagement_end_year})"
    ).insert().await?;
    Ok(())
}

fn protect_document(firm_id: i64, document: Option<&str>) -> laravel::Result<(Option<String>, Option<String>)> {
    let Some(document) = document else {
        return Ok((None, None));
    };
    Ok((
        Some(crypt::encrypt_string(document)?),
        Some(crm_conflicts::document_index(firm_id, document)?),
    ))
}

#[derive(db::FromRow)]
pub struct ConflictRecord {
    pub id: i64,
    pub kind: String,
    pub subject_name: Encrypted<String>,
    pub opposing_party_names: Encrypted<String>,
    pub triage_date: Date,
    pub erased_on: Date,
}

async fn audit(
    firm_id: i64,
    contact_id: i64,
    actor_id: Option<i64>,
    action: &str,
    basis: Basis,
    kept: bool,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        actor_id,
        action,
        Some("contact"),
        Some(contact_id),
        json!({"basis": basis.label(), "conflict_record_kept": kept}),
    )
    .await?;
    Ok(())
}
