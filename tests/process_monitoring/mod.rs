//! Public data extraction and monitoring (#70, ADR 0073): the provider sees only the CNJ number, the idempotent upsert
//! and the daily sweep, rate limiting and failures, sealed-case visibility, tenant isolation, stale-tab guards,
//! encryption at rest, rotation, retention, export and member-removal coverage. No network: every provider call goes
//! through `FakeProcessDataSource`.

use std::sync::Arc;
use std::time::Duration;

use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::process_monitoring::{
    self, FakeProcessDataSource, Handling, ProviderLimiter, REASON_RATE_LIMITED, REASON_UNAVAILABLE, RawMovement,
    SourceError,
};
use app::services::publications::rate_limiter::FakeClock;
use app::services::retention::{self, with_erasure};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

const CASE_NUMBER: &str = "1000123-35.2024.8.26.0100";
const CNJ_DIGITS: &str = "10001233520248260100";
const OTHER_CASE_NUMBER: &str = "0001234-32.2023.5.02.0001";
const OTHER_DIGITS: &str = "00012343220235020001";
const SECRET_TEXT: &str = "Despacho sigiloso sobre Fulano de Tal";

struct World {
    firm: Firm,
    admin: User,
    lawyer: User,
    colaborador: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

async fn world() -> laravel::Result<World> {
    Ok(World {
        firm: Firm::query()
            .filter(Firm::slug.eq("gammaro-goncalves"))
            .first_or_fail()
            .await?,
        admin: user_by_email("admin@gammarogoncalves.com.br").await?,
        lawyer: user_by_email("autonomo@gammarogoncalves.com.br").await?,
        colaborador: user_by_email("colaborador@gammarogoncalves.com.br").await?,
    })
}

async fn case(w: &World, number: &str, responsible: &User) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Ação de cobrança",
        case_number: Some(number.to_string()),
        responsible_user_id: Some(responsible.id),
    })
    .await
}

fn movement(id: &str, unix: i64, text: &str) -> RawMovement {
    RawMovement {
        source_movement_id: id.to_string(),
        occurred_unix: unix,
        code: Some("Juntada".to_string()),
        description: text.to_string(),
    }
}

fn limiter() -> (ProviderLimiter, Arc<FakeClock>) {
    let clock = Arc::new(FakeClock::default());
    (
        ProviderLimiter::new(clock.clone(), process_monitoring::rate_limiter::SPACING),
        clock,
    )
}

async fn monitor_of(case_id: i64) -> laravel::Result<(i64, i64)> {
    db::query!("SELECT id, revision FROM process_monitors WHERE legal_case_id = {case_id}")
        .select_as::<(i64, i64)>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::abort(500))
}

async fn make_due(monitor_id: i64) -> laravel::Result<()> {
    db::query!("UPDATE process_monitors SET last_checked_at = now() - interval '30 hours' WHERE id = {monitor_id}")
        .update()
        .await?;
    Ok(())
}

async fn movement_count(monitor_id: i64, status: &str) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT count(*) FROM process_movements WHERE monitor_id = {monitor_id} AND status = {status}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

async fn notifications(user_id: i64) -> laravel::Result<Vec<(String, String)>> {
    db::query!("SELECT title, body FROM in_app_notifications WHERE user_id = {user_id} AND kind = 'processo.andamento'")
        .select_as::<(String, String)>()
        .await
}

mod actions_and_lgpd;
mod enabling_and_sweep;
mod sealed_opt_in;
mod unreadable;
