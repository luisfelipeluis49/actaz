use laravel::db::{self, query};
use laravel::time::civil::Date;
use laravel::{crypt, now};
use serde_json::{Value, json};

use crate::events::ProposalChanged;
use crate::models::proposal::{Proposal, ProposalEventKind};
use crate::models::record_activity;
use crate::services::crm_funnel::field_error;
use crate::support::fees::Severity;

use super::{ProposalTerms, Review, valid_until};

pub async fn issue(
    proposal: &Proposal,
    actor: i64,
    today: Date,
    review: &Review,
    codes: &[String],
    terms: &ProposalTerms,
) -> laravel::Result<()> {
    if proposal.status != "draft" || review.assessment.blocked() {
        return Err(field_error(
            "proposal",
            "Resolva os bloqueios antes de registrar o envio.",
        ));
    }
    let expected = confirmed_warnings(review, codes)?;
    let valid_until = valid_until(today, terms.validity_days.unwrap_or_default())?;
    let issuance = crypt::encrypt(json!({
        "review": review,
        "confirmation": {"user_id": actor, "codes": expected, "recorded_at": now().timestamp()},
    }))?;
    let (id, firm_id, opportunity_id) = (proposal.id, proposal.firm_id, proposal.opportunity_id);
    query!(
        "UPDATE proposals SET status = 'sent', sent_on = {today}, valid_until = {valid_until}, issuance = {issuance}
         WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} AND id = {id} AND status = 'draft'"
    )
    .update()
    .await?;
    log_sent(proposal, actor, &expected).await
}

async fn log_sent(proposal: &Proposal, actor: i64, expected: &[&str]) -> laravel::Result<()> {
    let (id, firm_id, opportunity_id) = (proposal.id, proposal.firm_id, proposal.opportunity_id);
    let metadata = json!({
        "proposal_id": id, "opportunity_id": opportunity_id, "version": proposal.version,
        "status": "sent", "warnings": expected,
    });
    if !expected.is_empty() {
        log(
            firm_id,
            opportunity_id,
            id,
            Some(actor),
            ProposalEventKind::Confirmed,
            metadata.clone(),
        )
        .await?;
    }
    log(
        firm_id,
        opportunity_id,
        id,
        Some(actor),
        ProposalEventKind::Sent,
        metadata,
    )
    .await
}

/// The codes of the review's warnings; every one must be confirmed, and nothing else.
fn confirmed_warnings(review: &Review, codes: &[String]) -> laravel::Result<Vec<&'static str>> {
    let warnings = review
        .assessment
        .findings
        .iter()
        .filter(|finding| finding.severity == Severity::Warn);
    let expected: Vec<_> = warnings.map(|finding| finding.code).collect();
    if codes.len() != expected.len() || expected.iter().any(|code| !codes.iter().any(|c| c == code)) {
        return Err(field_error(
            "confirmations",
            "Confirme todos os avisos desta versão antes de registrar o envio.",
        ));
    }
    Ok(expected)
}

/// A conditional update claims expiry exactly once, including concurrent reads.
pub async fn expire(firm_id: i64, opportunity_id: i64, today: Date) -> laravel::Result<()> {
    db::transaction(async |_| {
        let expired = query!(
            "UPDATE proposals SET status = 'expired', resolved_on = {today}
             WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id}
             AND status = 'sent' AND valid_until < {today} RETURNING id"
        )
        .select_as::<Expired>()
        .await?;
        for row in expired {
            log(
                firm_id,
                opportunity_id,
                row.id,
                None,
                ProposalEventKind::Expired,
                json!({}),
            )
            .await?;
        }
        Ok(())
    })
    .await
}

#[derive(db::FromRow)]
struct Expired {
    id: i64,
}

pub async fn resolve(proposal: &Proposal, actor: i64, today: Date, accepted: bool) -> laravel::Result<()> {
    let (id, firm_id, opportunity_id) = (proposal.id, proposal.firm_id, proposal.opportunity_id);
    let status = if accepted { "accepted" } else { "rejected" };
    let kind = if accepted {
        ProposalEventKind::Accepted
    } else {
        ProposalEventKind::Rejected
    };
    let updated = query!(
        "UPDATE proposals SET status = {status}, resolved_on = {today}
         WHERE firm_id = {firm_id} AND opportunity_id = {opportunity_id} AND id = {id}
             AND status = 'sent' AND valid_until >= {today} RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    if updated.is_none() {
        return Err(field_error(
            "proposal",
            "Registre a resposta em uma proposta enviada e dentro da validade.",
        ));
    }
    log(firm_id, opportunity_id, id, Some(actor), kind, json!({})).await
}

pub(super) async fn log(
    firm_id: i64,
    opportunity_id: i64,
    id: i64,
    actor: Option<i64>,
    kind: ProposalEventKind,
    metadata: Value,
) -> laravel::Result<()> {
    record_activity(
        Some(firm_id),
        actor,
        kind.action(),
        Some("Proposal"),
        Some(id),
        metadata,
    )
    .await?;
    ProposalChanged {
        firm_id,
        opportunity_id,
        proposal_id: id,
        actor_user_id: actor,
        kind,
    }
    .dispatch()
    .await?;
    Ok(())
}
