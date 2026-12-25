//! Making a lead a client without a deal won in the funnel (#519): its case already has work to bill. The check for
//! conflicts of interest is the one of "Ganho" (ADR 0025).
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::opportunity::Opportunity;
use crate::models::{User, record_activity};
use crate::services::crm_conflicts::{self, Subject};
use crate::services::crm_funnel::{field_error, lock_funnel};

const NO_OPPORTUNITY: &str = "A verificação de conflito de interesses precisa de uma oportunidade aberta. Abra o contato, crie uma em “Nova oportunidade” e tente de novo.";

/// What stopped the conversion.
enum Refusal {
    /// The check needs an opportunity, which holds the opposing parties and the clearance. `Subject::Contact` has neither.
    NoOpportunity,
    /// A match that nobody cleared, or a check that did not finish: the deal shows it.
    Conflict(&'static str),
    /// A record of the firm that no key opens. Nothing on the deal can release it.
    Unreadable(&'static str),
}

impl From<Refusal> for laravel::Error {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::NoOpportunity => field_error("contact", NO_OPPORTUNITY),
            Refusal::Conflict(message) => {
                let text = format!("{message} Abra a oportunidade do contato no funil para verificar e liberar.");
                field_error("contact", &text)
            }
            Refusal::Unreadable(message) => field_error("contact", message),
        }
    }
}

/// Makes the contact a client, on the legal basis of the engagement (LGPD art. 7º V), as when one is registered. A
/// contact that already is one stays as it is.
///
/// The status is `active`, never `converted`: only the funnel sets that one, and it takes it back when a deal is reopened.
pub async fn make_client(firm_id: i64, contact_id: i64, actor: &User) -> laravel::Result<()> {
    // The refusal leaves the transaction as a value, so that the log of the check stays.
    let outcome = db::transaction(async |tx| convert_tx(tx, (firm_id, contact_id), actor).await).await?;
    outcome.map_err(laravel::Error::from)
}

/// Locks as the funnel does: the firm, then the contact, then its opportunities.
async fn convert_tx(
    tx: &mut Transaction<'_>,
    (firm_id, contact_id): (i64, i64),
    actor: &User,
) -> laravel::Result<Result<(), Refusal>> {
    lock_funnel(tx, firm_id).await?;
    let is_lead = db::query!(
        "SELECT contact_type='lead' FROM contacts
         WHERE firm_id={firm_id} AND id={contact_id} AND anonymized_at IS NULL FOR UPDATE"
    )
    .scalar::<bool>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    if !is_lead {
        return Ok(Ok(()));
    }
    if let Some(refusal) = refusal(firm_id, contact_id, actor).await? {
        return Ok(Err(refusal));
    }
    db::query!(
        "UPDATE contacts SET contact_type='client', status='active', legal_basis='lgpd_7_v', updated_at=now()
         WHERE firm_id={firm_id} AND id={contact_id}"
    )
    .update()
    .await?;
    let (firm, by, subject) = (Some(firm_id), Some(actor.id), Some(contact_id));
    let origin = json!({"origin": "invoicing"});
    record_activity(firm, by, "contact.converted", Some("contact"), subject, origin).await?;
    Ok(Ok(()))
}

/// Screens every open opportunity of the contact, each with its own opposing parties and its own clearance. A lost one
/// does not count: its matter ended, and nobody can clear it any more.
async fn refusal(firm_id: i64, contact_id: i64, actor: &User) -> laravel::Result<Option<Refusal>> {
    let open = db::query!(
        "SELECT * FROM opportunities WHERE firm_id={firm_id} AND contact_id={contact_id} AND status='open'
         ORDER BY id FOR UPDATE"
    )
    .select_as::<Opportunity>()
    .await?;
    if open.is_empty() {
        return Ok(Some(Refusal::NoOpportunity));
    }
    for opportunity in &open {
        let report = crm_conflicts::screen(opportunity, actor, true).await?.report;
        if let Some(message) = report.win_refusal() {
            Subject::from(opportunity)
                .log(actor, "conflict_blocked", json!({}))
                .await?;
            let is_open = report.unresolved;
            return Ok(Some(if is_open {
                Refusal::Conflict(message)
            } else {
                Refusal::Unreadable(message)
            }));
        }
    }
    Ok(None)
}
