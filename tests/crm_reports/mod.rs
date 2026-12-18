use app::models::Contact;
use laravel::db::query;
use laravel::model::create;

use crate::common::crm::{seed, user};

mod privacy;
mod rollups;

const PATH: &str = "/erp/crm/relatorios";

/// The membership id of a seeded user in one firm (the responsible member of an opportunity).
async fn membership(firm_id: i64, login: &str) -> laravel::Result<i64> {
    let email = format!("{login}@gammarogoncalves.com.br");
    Ok(query!(
        "SELECT fu.id FROM firm_user fu JOIN users u ON u.id = fu.user_id
         WHERE fu.firm_id = {firm_id} AND u.email = {email}"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

struct Spec<'a> {
    status: &'a str,
    area: &'a str,
    created: &'a str,
    /// `won_at` or `lost_at`; ignored for open opportunities.
    decided: &'a str,
    responsible: Option<i64>,
    reason: Option<&'a str>,
    source: &'a str,
}

impl<'a> Spec<'a> {
    /// A civel opportunity with no responsible member and no loss reason.
    fn new(status: &'a str, source: &'a str, created: &'a str, decided: &'a str) -> Self {
        Self {
            status,
            area: "civel",
            created,
            decided,
            responsible: None,
            reason: None,
            source,
        }
    }
}

/// Inserts a contact and one opportunity in the firm's stage of the matching kind.
async fn opportunity(firm_id: i64, spec: Spec<'_>) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() { firm_id: firm_id, name: "Pessoa de Teste" })
        .await?
        .id;
    let Spec {
        status,
        area,
        created,
        decided,
        responsible,
        reason,
        source,
    } = spec;
    query!(
        "UPDATE contacts SET source = {source}, created_at = {created}::timestamptz
         WHERE firm_id = {firm_id} AND id = {contact}"
    )
    .update()
    .await?;
    Ok(query!(
        "INSERT INTO opportunities (firm_id, contact_id, title, stage_id, practice_area, status,
                                    responsible_member_id, created_at, won_at, lost_at, loss_reason)
         SELECT {firm_id}, {contact}, 'Atendimento de teste', id, {area}, kind, {responsible},
                {created}::timestamptz,
                CASE WHEN kind = 'won' THEN {decided}::timestamptz END,
                CASE WHEN kind = 'lost' THEN {decided}::timestamptz END,
                CASE WHEN kind = 'lost' THEN {reason} END
         FROM funnel_stages WHERE firm_id = {firm_id} AND kind = {status}
         ORDER BY position LIMIT 1
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap())
}

/// A retained row as retention writes it when a lead is erased (no opportunity id, no contact data).
struct Retained<'a> {
    month: &'a str,
    area: &'a str,
    source: Option<&'a str>,
    outcome: &'a str,
    reason: Option<&'a str>,
    assignee: Option<i64>,
    count: i64,
}

impl<'a> Retained<'a> {
    /// A retained civel row with outcome `won` and no loss reason.
    fn won(month: &'a str, source: &'a str, assignee: Option<i64>, count: i64) -> Self {
        Self {
            month,
            area: "civel",
            source: Some(source),
            outcome: "won",
            reason: None,
            assignee,
            count,
        }
    }
}

async fn aggregate(firm_id: i64, row: Retained<'_>) -> laravel::Result<()> {
    let Retained {
        month,
        area,
        source,
        outcome,
        reason,
        assignee,
        count,
    } = row;
    query!(
        "INSERT INTO crm_funnel_aggregates (firm_id, period_month, practice_area, source_channel, outcome,
                                            loss_reason, assignee_membership_id, count)
         VALUES ({firm_id}, {month}::date, {area}, {source}, {outcome}, {reason}, {assignee}, {count})"
    )
    .insert()
    .await?;
    Ok(())
}
