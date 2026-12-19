//! Tribunal freshness monitor (#90): DJEN's tribunal list is stored globally, and the inbox and dashboard warn about
//! tribunals of the firm's active cases without a batch for N business days (court calendar, #25). All HTTP is
//! faked with a synthetic fixture; CI never calls DJEN.

use std::sync::Arc;

use app::jobs::CheckTribunalFreshness;
use app::models::calendar_entry::CalendarScope;
use app::models::{CalendarEntry, Court, DjenTribunal, Firm, FirmUser, LegalCase, Profile, User};
use app::services::publications::djen::DEFAULT_BASE_URL;
use app::services::publications::freshness::{
    business_days_without_batch, fetch_statuses, parse_statuses, stale_tribunals, store_statuses,
};
use app::services::publications::rate_limiter::{FakeClock, RateLimiter};
use app::support::deadlines::{CalendarEntryType, CourtRef};
use laravel::http::client::{self, Request};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::date;
use serde_json::Value;

const LIST: &str = include_str!("fixtures/djen/tribunal.json");

fn list() -> Value {
    serde_json::from_str(LIST).expect("fixture")
}

fn limiter() -> RateLimiter {
    RateLimiter::new(Arc::new(FakeClock::default()))
}

async fn user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn firm_a() -> laravel::Result<Firm> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm"))
}

async fn active_case(firm_id: i64, number: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        title: format!("Processo {number}"),
        case_number: Some(number.to_string()),
        status: "active",
    })
    .await
}

async fn store_fixture() -> laravel::Result<()> {
    store_statuses(&parse_statuses(&list()), laravel::now().timestamp()).await?;
    Ok(())
}

#[laravel::test]
async fn fetches_the_tribunal_list_through_the_limiter(_: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("comunicaapi.pje.jus.br/api/v1/comunicacao/tribunal", list())
        .prevent_stray_requests();

    let statuses = fetch_statuses(DEFAULT_BASE_URL, &limiter()).await.expect("fetched");

    assert_eq!(statuses.len(), 6);
    let trf3 = statuses.iter().find(|s| s.acronym == "TRF3").expect("TRF3");
    assert_eq!(trf3.last_sent_on, Some(date(2026, 12, 2)), "latest of its two listings");
    http.assert_sent(|request: &Request| request.url().ends_with("/api/v1/comunicacao/tribunal"));

    Ok(())
}

#[laravel::test]
async fn a_failed_check_reports_no_url_or_body(_: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with("comunicaapi.pje.jus.br/*", 503)
        .prevent_stray_requests();

    let error = fetch_statuses(DEFAULT_BASE_URL, &limiter()).await.expect_err("503");

    assert_eq!(error.http_status, Some(503));
    assert!(!error.to_string().contains("http"));

    Ok(())
}

#[laravel::test]
async fn storing_is_an_upsert_into_the_global_table(_: Application) -> laravel::Result<()> {
    store_fixture().await?;
    store_fixture().await?;

    assert_eq!(DjenTribunal::query().count().await?, 6);
    let tjsp = DjenTribunal::query()
        .filter(DjenTribunal::acronym.eq("TJSP"))
        .first()
        .await?
        .expect("TJSP");
    assert_eq!(tjsp.state.as_deref(), Some("SP"));
    assert_eq!(tjsp.last_sent_on, Some(date(2026, 12, 3)));

    Ok(())
}

#[laravel::test]
async fn the_scheduled_check_does_nothing_while_the_flags_are_off(app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();

    // DJEN_IMPORT_ENABLED defaults to true (#107); DJEN_FRESHNESS_ENABLED still defaults to false.
    app.job(CheckTribunalFreshness::default()).await.assert_succeeded();

    http.assert_nothing_sent();
    assert_eq!(DjenTribunal::query().count().await?, 0);

    Ok(())
}

async fn seed_tjsp_closure(firm_id: i64) -> laravel::Result<()> {
    let court = Court::query()
        .filter(Court::segment.eq(8) & Court::tribunal_code.eq(26))
        .first()
        .await?
        .expect("TJSP seeded");
    create!(CalendarEntry::factory() {
        firm_id: Some(firm_id),
        scope: CalendarScope::Tribunal,
        court_id: Some(court.id),
        entry_type: CalendarEntryType::NoCourtBusiness,
        starts_on: date(2026, 11, 10),
        ends_on: date(2026, 11, 10),
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn counts_business_days_with_the_court_calendar(_: Application) -> laravel::Result<()> {
    let firm = firm_a().await?;
    let tjsp = CourtRef::new(8, 26);

    // Fri 27/11 → Tue 01/12: only Mon 30/11 is a business day without a batch (today is not counted).
    assert_eq!(
        business_days_without_batch(firm.id, &tjsp, date(2026, 11, 27), date(2026, 12, 1)).await?,
        1
    );
    // Fri 30/10 → Wed 04/11: Mon 02/11 is Finados (Lei 10.607/2002), so only Tue 03/11 counts.
    assert_eq!(
        business_days_without_batch(firm.id, &tjsp, date(2026, 10, 30), date(2026, 11, 4)).await?,
        1
    );

    // A TJSP-only closure (#25 court calendar) is skipped for TJSP but not for TRT2.
    seed_tjsp_closure(firm.id).await?;
    assert_eq!(
        business_days_without_batch(firm.id, &tjsp, date(2026, 11, 9), date(2026, 11, 12)).await?,
        1
    );
    assert_eq!(
        business_days_without_batch(firm.id, &CourtRef::new(5, 2), date(2026, 11, 9), date(2026, 11, 12)).await?,
        2
    );

    Ok(())
}

#[laravel::test]
async fn flags_only_stale_tribunals_of_the_users_active_visible_cases(_: Application) -> laravel::Result<()> {
    let firm = firm_a().await?;
    let admin = user("admin@gammarogoncalves.com.br").await?;
    store_fixture().await?;

    active_case(firm.id, "1000123-35.2024.8.26.0100").await?; // TJSP: sent 03/12, fresh
    active_case(firm.id, "0001234-32.2023.5.02.0001").await?; // TRT2: sent 30/11, 3 business days
    let mut sealed = active_case(firm.id, "0005678-10.2024.4.03.6100").await?; // TRF3: sent 02/12, 1 business day
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Encerrado",
        case_number: Some("0000001-19.2024.6.26.0001".to_string()),
        status: "closed",
    })
    .await?; // TRE-SP is stale, but the case is closed

    let today = date(2026, 12, 4);
    let stale = stale_tribunals(admin.id, firm.id, today, 2).await?;
    let acronyms: Vec<&str> = stale.iter().map(|s| s.acronym.as_str()).collect();
    assert_eq!(acronyms, ["TRT2"]);
    assert_eq!(stale[0].business_days_without_batch, Some(3));
    assert_eq!(stale[0].active_cases, 1);

    // N is configurable: with N = 1, TRF3 (one business day) is flagged too.
    let stale = stale_tribunals(admin.id, firm.id, today, 1).await?;
    assert_eq!(stale.len(), 2);

    // A sealed case's tribunal is only considered for users who may see the case (#28).
    sealed.seal(admin.id).await?;
    let outsider = user("autonomo@gammarogoncalves.com.br").await?;
    let stale = stale_tribunals(outsider.id, firm.id, today, 1).await?;
    assert_eq!(stale.iter().map(|s| s.acronym.as_str()).collect::<Vec<_>>(), ["TRT2"]);

    Ok(())
}

async fn seed_other_firm_admin() -> laravel::Result<User> {
    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("profile");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok(admin_b)
}

#[laravel::test]
async fn the_inbox_and_dashboard_show_the_warning_per_firm(app: Application) -> laravel::Result<()> {
    let firm = firm_a().await?;
    let admin = user("admin@gammarogoncalves.com.br").await?;
    store_fixture().await?;
    active_case(firm.id, "0001234-32.2023.5.02.0001").await?;

    let admin_b = seed_other_firm_admin().await?;

    // TRT2's last batch (30/11/2026) is at least 2 business days old from any day after 02/12/2026.
    app.get("/erp/juridico/publicacoes")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .component("Erp/Law/Publications/Index")
        .has_count("stale_tribunals", 1)
        .equals("stale_tribunals.0.acronym", "TRT2");
    app.get("/erp")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("publication_ops.stale_tribunals.0.acronym", "TRT2");

    // Firm B has no cases in TRT2: no warning, and nothing about firm A leaks.
    app.get("/erp/juridico/publicacoes")
        .acting_as(&admin_b)
        .await
        .assert_inertia()
        .has_count("stale_tribunals", 0);
    app.get("/erp")
        .acting_as(&admin_b)
        .await
        .assert_inertia()
        .has_count("publication_ops.stale_tribunals", 0);

    Ok(())
}
