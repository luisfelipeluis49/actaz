//! Expiration and obligation alerts (#68, ADR 0067): civil-date arithmetic, alert slots, the idempotent daily sweep,
//! recipients and confidentiality, renewal, snooze bounds, stale-tab guards, erasure coverage and the HTTP surface.
//! No network and no LLM: the sweep is called directly with fixed instants.

use app::models::document_obligation::KIND_VALIDADE_PROCURACAO;
use app::models::{Firm, User};
use app::services::document_obligations::{self as ob, NewObligation};
use laravel::db;
use laravel::time::{Timestamp, civil};

mod arithmetic;
mod http;
mod lifecycle;
mod privacy;
mod sweep;

const DEFAULT_LEADS: [i64; 4] = [1, 7, 15, 30];

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid civil date")
}

/// 12:00 in São Paulo on the given civil day.
fn noon(day: &str) -> Timestamp {
    format!("{day}T15:00:00Z").parse().expect("valid timestamp")
}

// --- Fixtures -------------------------------------------------------------------------------------------------------

struct Fixture {
    firm: Firm,
    admin: User,
    autonomo: User,
    colaborador: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn fixture() -> laravel::Result<Fixture> {
    Ok(Fixture {
        firm: Firm::query()
            .filter(Firm::slug.eq("gammaro-goncalves"))
            .first_or_fail()
            .await?,
        admin: user_by_email("admin@gammarogoncalves.com.br").await?,
        autonomo: user_by_email("autonomo@gammarogoncalves.com.br").await?,
        colaborador: user_by_email("colaborador@gammarogoncalves.com.br").await?,
    })
}

async fn add(
    firm_id: i64,
    actor: &User,
    title: &str,
    due: &str,
    responsible: Option<i64>,
    case: Option<i64>,
) -> laravel::Result<i64> {
    ob::create(
        firm_id,
        actor.id,
        NewObligation {
            kind: KIND_VALIDADE_PROCURACAO,
            title,
            notes: Some("Observação interna"),
            legal_case_id: case,
            contact_id: None,
            vault_document_id: None,
            due_on: date(due),
            recurrence_kind: "none",
            recurrence_interval_days: None,
            recurrence_ends_on: None,
            lead_days: &DEFAULT_LEADS,
            responsible_user_id: responsible,
        },
    )
    .await
}

async fn notifications(user: &User) -> laravel::Result<Vec<(String, String)>> {
    let user_id = user.id;
    db::query!("SELECT title, body FROM in_app_notifications WHERE user_id = {user_id} ORDER BY id")
        .select_as::<(String, String)>()
        .await
}

async fn sweep_at(day: &str) -> laravel::Result<ob::SweepReport> {
    Box::pin(ob::sweep(noon(day))).await
}

async fn set_suspended(firm_id: i64, user: &User) -> laravel::Result<()> {
    let user_id = user.id;
    db::query!(
        "UPDATE firm_user SET active = false, status = 'suspenso' WHERE firm_id = {firm_id} AND user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}
