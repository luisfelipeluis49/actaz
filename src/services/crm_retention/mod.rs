use laravel::db::{self, Transaction, query};
use laravel::time::civil::Date;

use crate::models::Firm;
use crate::services::{crm_funnel, retention};
use crate::support::civil_periods::add_months_cc132;

mod conflict;
mod process;

pub use conflict::ConflictRecord;
use conflict::audit;
use process::{enable_erasure, process, restore_erasure};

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
                (c.contact_type = 'client' OR COALESCE(o.won, false)) AS client, COALESCE(o.open, false) AS open, o.lost_on,
                GREATEST((c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date, i.last_on) AS last_activity, l.closed_on, (l.linked OR EXISTS (SELECT 1 FROM domicilio_clients d
                    WHERE d.firm_id = c.firm_id AND d.contact_id = c.id)) AS linked
                ,( COALESCE((SELECT sum(r.gross_cents) FROM client_fund_receipts r
                        WHERE r.firm_id=c.firm_id AND r.contact_id=c.id
                          AND NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)),0)
                    -COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                        WHERE s.firm_id=c.firm_id AND s.contact_id=c.id
                          AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0)
                ) <> 0 AS client_fund_balance_outstanding, (EXISTS(SELECT 1 FROM finance_titles t JOIN finance_title_links tl ON tl.firm_id=t.firm_id AND tl.title_id=t.id
                    LEFT JOIN legal_cases title_case ON title_case.firm_id=tl.firm_id AND title_case.id=tl.legal_case_id
                    WHERE tl.firm_id=c.firm_id AND (tl.contact_id=c.id OR title_case.contact_id=c.id)
                      AND t.status IN ('aberto','parcial')) OR EXISTS(SELECT 1 FROM finance_charges ch JOIN finance_title_links tl ON tl.firm_id=ch.firm_id AND tl.title_id=ch.title_id
                    LEFT JOIN legal_cases charge_case ON charge_case.firm_id=tl.firm_id AND charge_case.id=tl.legal_case_id
                    WHERE tl.firm_id=c.firm_id AND (tl.contact_id=c.id OR charge_case.contact_id=c.id)
                      AND ch.status NOT IN ('recebido','cancelado','refundado','pago_apos_cancelamento','pago_simulado'))
                 OR EXISTS(SELECT 1 FROM case_fee_events e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                    WHERE e.firm_id=c.firm_id AND (e.client_contact_id=c.id OR lc.contact_id=c.id OR e.opposing_contact_id=c.id)
                      AND e.stage NOT IN ('receita_realizada','cancelado'))) AS finance_obligation_live, finance_document_retention_until(c.firm_id,c.id,NULL) AS finance_retention_until
         FROM contacts c CROSS JOIN LATERAL (
             SELECT bool_or(status = 'won') AS won, bool_or(status = 'open') AS open, max((lost_at AT TIME ZONE 'America/Sao_Paulo')::date) AS lost_on
             FROM opportunities WHERE firm_id = c.firm_id AND contact_id = c.id
         ) o
         CROSS JOIN LATERAL (
             SELECT max((occurred_at AT TIME ZONE 'America/Sao_Paulo')::date) AS last_on
             FROM contact_interactions WHERE firm_id = c.firm_id AND contact_id = c.id
         ) i
         CROSS JOIN LATERAL (
             SELECT count(*) > 0 AS linked, CASE WHEN bool_and(status IN ({...final_statuses}) AND closed_on IS NOT NULL) THEN max(closed_on) END AS closed_on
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
    tx: &mut Transaction<'_>,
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
        let Some(&(last,)) = ids.last() else {
            break;
        };
        cursor = last;
        for (contact_id,) in ids {
            changed += purge_contact_if_due(firm_id, contact_id, today).await?;
        }
    }
    purge_expired_lead_conflicts(firm_id, today).await?;
    Ok(changed)
}

/// Purges the contact when its retention period ended; returns how many contacts changed.
async fn purge_contact_if_due(firm_id: i64, contact_id: i64, today: Date) -> laravel::Result<u64> {
    if !due(firm_id, contact_id).await?.is_some_and(|due| today >= due.on) {
        return Ok(0);
    }
    db::transaction(async |tx| {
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
    .await
}

async fn purge_expired_lead_conflicts(firm_id: i64, today: Date) -> laravel::Result<()> {
    db::transaction(async |_| {
        let previous = enable_erasure().await?;
        query!(
            "DELETE FROM crm_conflict_records WHERE firm_id = {firm_id} AND kind = 'ex_lead' AND purge_on <= {today}"
        )
        .delete()
        .await?;
        restore_erasure(previous).await
    })
    .await
}

/// Keeps the contact from being erased, anonymized or merged until the caller's transaction ends; `false` when they are
/// already gone.
///
/// Locks around a contact are taken in one order, so that no two transactions wait for each other: the firm, the
/// contact, the assistant's runs (by id), what belongs to a run, its session. Merges and both erasures take the firm
/// and the contact exclusively before they change anything. Whoever only adds rows about the contact takes both here,
/// before its first insert, and shares them with others who do.
pub async fn hold_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
    crm_funnel::hold_firm(tx, firm_id).await?;
    Ok(tx
        .query("SELECT id FROM contacts WHERE firm_id = $1 AND id = $2 AND anonymized_at IS NULL FOR SHARE")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<i64>()
        .await?
        .is_some())
}

/// The exclusive side of [`hold_contact`].
async fn lock_contact(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<bool> {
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
