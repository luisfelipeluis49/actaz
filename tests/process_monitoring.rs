//! Public data extraction and monitoring (#70, ADR 0073): the provider sees only the CNJ number, the idempotent upsert
//! and the daily sweep, rate limiting and failures, sealed-case visibility, tenant isolation, stale-tab guards,
//! encryption at rest, rotation, retention, export and member-removal coverage. No network: every provider call goes
//! through `FakeProcessDataSource`.

use std::sync::Arc;
use std::time::Duration;

use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::seeders;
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

async fn world(app: &Application) -> laravel::Result<World> {
    app.seed(seeders::database).await;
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

// --- Enabling ---------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn enabling_seals_the_cnj_and_is_an_atomic_upsert(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;

    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let stored = db::query!("SELECT cnj_number_encrypted, tribunal FROM process_monitors WHERE id = {id}")
        .select_as::<(String, String)>()
        .await?
        .remove(0);
    assert!(!stored.0.contains(CNJ_DIGITS), "the CNJ number is sealed at rest");
    assert_eq!(stored.1, "8.26");

    // A second enable while active is a 409, never a duplicate row.
    assert!(
        process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake")
            .await
            .is_err()
    );
    let rows = db::query!("SELECT count(*) FROM process_monitors WHERE legal_case_id = {legal_case.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(rows, Some(1));

    // Stale tab: the revision must match; then a disabled monitor can be enabled again on the same row.
    let (_, revision) = monitor_of(legal_case.id).await?;
    assert!(
        process_monitoring::deactivate(w.firm.id, w.admin.id, id, revision + 1)
            .await
            .is_err()
    );
    process_monitoring::deactivate(w.firm.id, w.admin.id, id, revision).await?;
    assert!(
        process_monitoring::deactivate(w.firm.id, w.admin.id, id, revision + 1)
            .await
            .is_err()
    );
    let again = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    assert_eq!(again, id);
    Ok(())
}

#[laravel::test]
async fn extrajudicial_and_unnumbered_cases_cannot_be_monitored(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let unnumbered = create!(LegalCase::factory() { firm_id: w.firm.id, title: "Sem número" }).await?;
    assert!(
        process_monitoring::enable(w.firm.id, w.admin.id, &unnumbered, "fake")
            .await
            .is_err()
    );
    let extrajudicial = create!(LegalCase::factory().extrajudicial() { firm_id: w.firm.id }).await?;
    assert!(
        process_monitoring::enable(w.firm.id, w.admin.id, &extrajudicial, "fake")
            .await
            .is_err()
    );
    Ok(())
}

// --- The daily sweep ------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_sweep_upserts_idempotently_and_notifies_only_new_movements(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(
        CNJ_DIGITS,
        movement("m-1", 1_790_000_000, "Petição inicial distribuída"),
    );
    let (limiter, _) = limiter();

    // First check: the history is a baseline (lida) and nobody is notified.
    let report = Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    assert_eq!((report.checked, report.new_movements, report.notified), (1, 1, 0));
    assert_eq!(movement_count(id, "lida").await?, 1);
    assert!(notifications(w.lawyer.id).await?.is_empty());

    // Checked within the last 20 hours: not due again.
    assert_eq!(Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?.checked, 0);

    // A new movement appears: one nova row and one notification to the responsible lawyer.
    fake.add(CNJ_DIGITS, movement("m-2", 1_790_100_000, "Conclusos para despacho"));
    make_due(id).await?;
    let report = Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    // The responsible lawyer and the member who enabled the monitor, each once.
    assert_eq!((report.new_movements, report.notified), (1, 2));
    assert_eq!(movement_count(id, "nova").await?, 1);
    let sent = notifications(w.lawyer.id).await?;
    assert_eq!(sent.len(), 1);
    assert!(
        !sent[0].0.contains("cobrança") && !sent[0].1.contains("cobrança"),
        "no case title"
    );
    assert!(!sent[0].1.contains("Conclusos"), "no movement text");

    // Replaying the same answer inserts nothing and notifies nobody (ON CONFLICT DO NOTHING).
    make_due(id).await?;
    let report = Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    assert_eq!((report.checked, report.new_movements, report.notified), (1, 0, 0));
    assert_eq!(notifications(w.lawyer.id).await?.len(), 1);
    let total = db::query!("SELECT count(*) FROM process_movements WHERE monitor_id = {id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(total, Some(2));

    // No deadline is ever created by a movement.
    let deadlines = db::query!("SELECT count(*) FROM deadlines WHERE legal_case_id = {legal_case.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(deadlines, Some(0));
    Ok(())
}

#[laravel::test]
async fn the_provider_receives_only_the_cnj_number_and_the_court(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    let queries = fake.queries();
    assert_eq!(queries.len(), 1);
    assert_eq!(queries[0].cnj_digits, CNJ_DIGITS);
    assert_eq!(queries[0].tribunal, "8.26");
    Ok(())
}

#[laravel::test]
async fn movement_text_is_sealed_at_rest(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("m-1", 1_790_000_000, SECRET_TEXT));
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    let (stored, digest) =
        db::query!("SELECT description_encrypted, raw_sha256 FROM process_movements WHERE monitor_id = {id}")
            .select_as::<(String, String)>()
            .await?
            .remove(0);
    assert!(!stored.contains("Fulano"));
    assert_eq!(digest.len(), 64);
    // The keyed digest is not a plain SHA-256 of the text.
    assert_ne!(digest, app::services::signing::sha256_hex(SECRET_TEXT.as_bytes()));
    Ok(())
}

#[laravel::test]
async fn failures_store_a_code_only_and_the_sweep_continues(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let first = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let second = case(&w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    let a = process_monitoring::enable(w.firm.id, w.admin.id, &first, "fake").await?;
    let b = process_monitoring::enable(w.firm.id, w.admin.id, &second, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.fail_with(Some(SourceError {
        http_status: Some(503),
        reason: REASON_UNAVAILABLE,
    }));
    let (limiter, clock) = limiter();

    let report = Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    assert_eq!((report.checked, report.failed, report.rate_limited), (2, 2, false));
    for id in [a, b] {
        let row = db::query!("SELECT last_error, consecutive_failures FROM process_monitors WHERE id = {id}")
            .select_as::<(Option<String>, i32)>()
            .await?
            .remove(0);
        assert_eq!(row, (Some("unavailable".to_string()), 1));
    }
    // The second fetch waited for the provider spacing.
    assert_eq!(clock.sleeps(), vec![process_monitoring::rate_limiter::SPACING]);

    // A later healthy answer clears the error.
    fake.fail_with(None);
    make_due(a).await?;
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    let row = db::query!("SELECT last_error, consecutive_failures FROM process_monitors WHERE id = {a}")
        .select_as::<(Option<String>, i32)>()
        .await?
        .remove(0);
    assert_eq!(row, (None, 0));
    Ok(())
}

#[laravel::test]
async fn the_first_429_ends_the_run_and_pauses_the_provider(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let first = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let second = case(&w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    process_monitoring::enable(w.firm.id, w.admin.id, &first, "fake").await?;
    let b = process_monitoring::enable(w.firm.id, w.admin.id, &second, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.fail_with(Some(SourceError {
        http_status: Some(429),
        reason: REASON_RATE_LIMITED,
    }));
    let (limiter, clock) = limiter();

    let report = Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    assert!(report.rate_limited);
    assert_eq!(report.checked, 1, "the rest waits for the next run");
    assert_eq!(fake.queries().len(), 1);

    // The untouched monitor was never checked; the next acquire waits out the pause.
    let never = db::query!("SELECT last_checked_at IS NULL FROM process_monitors WHERE id = {b}")
        .scalar::<bool>()
        .await?;
    assert_eq!(never, Some(true));
    limiter.acquire().await;
    assert_eq!(clock.sleeps().last().copied(), Some(Duration::from_secs(60)));
    Ok(())
}

#[laravel::test]
async fn inactive_monitors_and_other_providers_are_skipped(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let first = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let second = case(&w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    let a = process_monitoring::enable(w.firm.id, w.admin.id, &first, "fake").await?;
    process_monitoring::enable(w.firm.id, w.admin.id, &second, "judit").await?;
    let (_, revision) = monitor_of(first.id).await?;
    process_monitoring::deactivate(w.firm.id, w.admin.id, a, revision).await?;

    let fake = FakeProcessDataSource::new();
    let (limiter, _) = limiter();
    let report = Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    assert_eq!(report.checked, 0);
    assert!(fake.queries().is_empty());
    Ok(())
}

#[laravel::test]
async fn without_a_configured_key_monitoring_is_disabled(_app: Application) -> laravel::Result<()> {
    let laravel_config = laravel::config();
    let config = laravel_config.section::<app::config::services::ProcessMonitoring>();
    let none = process_monitoring::ProcessSourceOverride::default();
    assert!(process_monitoring::resolve_source(&none, config)?.is_none());
    Ok(())
}

// --- Sealed cases and tenancy -----------------------------------------------------------------------------------------

#[laravel::test]
async fn a_sealed_case_is_not_monitored_and_stays_hidden_from_users_outside_its_allow_list(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    let mut sealed = case(&w, CASE_NUMBER, &w.lawyer).await?;
    // Monitored while still public: baseline, then one new movement for the admin.
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &sealed, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("s-1", 1_790_000_000, SECRET_TEXT));
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    fake.add(CNJ_DIGITS, movement("s-2", 1_790_100_000, "Novo despacho"));
    make_due(id).await?;
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;

    let lawyer_before = notifications(w.lawyer.id).await?.len();
    let admin_before = notifications(w.admin.id).await?.len();
    sealed.seal(w.admin.id).await?;
    db::query!("UPDATE legal_cases SET strict_seal = TRUE WHERE id = {sealed.id}")
        .update()
        .await?;
    // Sealing put the responsible lawyer on the allow-list; take them off to be an outsider who is still "responsible".
    db::query!("DELETE FROM case_members WHERE legal_case_id = {sealed.id} AND user_id = {w.lawyer.id}")
        .delete()
        .await?;
    let outsider_sees = LegalCase::can_view_id(w.lawyer.id, w.firm.id, Some(sealed.id)).await?;
    assert!(!outsider_sees);

    // Sealed cases are never monitored (ADR 0073 amendment): enabling is refused with the generic error, and the sweep
    // skips the monitor that already existed, so the CNJ number never reaches the provider again.
    let refused = process_monitoring::enable(w.firm.id, w.admin.id, &sealed, "fake").await;
    assert!(refused.is_err());
    let before = movement_count(id, "nova").await? + movement_count(id, "lida").await?;
    fake.add(CNJ_DIGITS, movement("s-3", 1_790_200_000, "Despacho depois do sigilo"));
    make_due(id).await?;
    let report = Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    assert_eq!(report.checked, 0);
    assert_eq!(
        movement_count(id, "nova").await? + movement_count(id, "lida").await?,
        before
    );
    let other = case(&w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    let mut other_sealed = other.clone();
    other_sealed.seal(w.admin.id).await?;
    assert!(
        process_monitoring::enable(w.firm.id, w.admin.id, &other_sealed, "fake")
            .await
            .is_err()
    );
    let candidates = process_monitoring::candidate_cases(w.admin.id, w.firm.id).await?;
    assert!(candidates.iter().all(|(case_id, _)| *case_id != other_sealed.id));

    // Nobody was notified after the seal, and no title leaks.
    assert_eq!(notifications(w.lawyer.id).await?.len(), lawyer_before);
    let sent = notifications(w.admin.id).await?;
    assert_eq!(sent.len(), admin_before);
    assert!(sent.iter().all(|(_, body)| !body.contains("sigiloso")));

    // Outside the allow-list every route is a plain 404.
    let (_, revision) = monitor_of(sealed.id).await?;
    app.post("/erp/juridico/monitoramento")
        .acting_as(&w.lawyer)
        .form([("legal_case_id", sealed.id.to_string())])
        .await
        .assert_status(404);
    let movement_id = db::query!("SELECT id FROM process_movements WHERE monitor_id = {id} AND status = 'nova'")
        .scalar::<i64>()
        .await?
        .expect("a new movement");
    app.post(format!(
        "/erp/juridico/cases/{}/andamentos/{movement_id}/triagem",
        sealed.id
    ))
    .acting_as(&w.lawyer)
    .form([("revision", "1")])
    .await
    .assert_status(404);
    app.get(format!("/erp/juridico/cases/{}", sealed.id))
        .acting_as(&w.lawyer)
        .await
        .assert_status(404);
    let _ = revision;
    Ok(())
}

#[laravel::test]
async fn another_firms_admin_gets_a_404_for_every_route(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("m-1", 1_790_000_000, "Despacho"));
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;

    let firm_b = create!(Firm::factory() { name: "Outro Escritório", slug: "outro-escritorio" }).await?;
    let admin_b = create!(User::factory() { name: "Admin B", email: "admin-b@outro.com.br" }).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile.id,
        active: true
    })
    .await?;

    let (_, revision) = monitor_of(legal_case.id).await?;
    app.post(format!("/erp/juridico/monitoramento/{id}/desativar"))
        .acting_as(&admin_b)
        .form([("revision", revision.to_string())])
        .await
        .assert_status(404);
    app.post("/erp/juridico/monitoramento")
        .acting_as(&admin_b)
        .form([("legal_case_id", legal_case.id.to_string())])
        .await
        .assert_status(404);
    let movement_id = db::query!("SELECT id FROM process_movements WHERE monitor_id = {id}")
        .scalar::<i64>()
        .await?
        .expect("movement");
    app.post(format!(
        "/erp/juridico/cases/{}/andamentos/{movement_id}/leitura",
        legal_case.id
    ))
    .acting_as(&admin_b)
    .form([("revision", "1")])
    .await
    .assert_status(404);

    // The other firm's page lists nothing of ours.
    let rows = process_monitoring::monitors_visible_to(admin_b.id, firm_b.id).await?;
    assert!(rows.is_empty());
    Ok(())
}

// --- Stale tabs and the movement state machine --------------------------------------------------------------------------

#[laravel::test]
async fn movement_actions_check_the_revision_and_follow_the_one_way_machine(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    fake.add(CNJ_DIGITS, movement("m-1", 1_790_000_000, "Despacho"));
    make_due(id).await?;
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    let m = db::query!("SELECT id, revision FROM process_movements WHERE monitor_id = {id}")
        .select_as::<(i64, i64)>()
        .await?
        .remove(0);

    let act = |handling, revision| {
        process_monitoring::handle_movement(w.firm.id, legal_case.id, w.admin.id, m.0, revision, handling)
    };
    assert!(act(Handling::Read, m.1 + 5).await.is_err(), "stale revision");
    act(Handling::Read, m.1).await?;
    assert!(act(Handling::Read, m.1 + 1).await.is_err(), "already read");
    act(Handling::Triage, m.1 + 1).await?;
    assert!(act(Handling::Triage, m.1 + 2).await.is_err(), "triaged is terminal");
    assert_eq!(movement_count(id, "triada").await?, 1);

    // A movement of another case is a 404 through this case's route.
    let other = case(&w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    assert!(
        process_monitoring::handle_movement(w.firm.id, other.id, w.admin.id, m.0, m.1 + 2, Handling::Triage)
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn pages_load_for_managers_only(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    app.get("/erp/juridico/monitoramento")
        .acting_as(&w.admin)
        .await
        .assert_ok();
    app.get("/erp/juridico/monitoramento")
        .acting_as(&w.colaborador)
        .await
        .assert_status(403);
    app.get(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&w.admin)
        .await
        .assert_ok();
    Ok(())
}

// --- LGPD, rotation, retention and member removal -------------------------------------------------------------------------

#[laravel::test]
async fn export_includes_only_non_sealed_cases_and_member_removal_cuts_references(
    app: Application,
) -> laravel::Result<()> {
    let w = world(&app).await?;
    let contact = create!(Contact::factory() { firm_id: w.firm.id, name: "Maria Cliente" }).await?;
    let open = create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Caso aberto",
        case_number: Some(CASE_NUMBER.to_string()),
        contact_id: Some(contact.id),
    })
    .await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Caso sigiloso",
        case_number: Some(OTHER_CASE_NUMBER.to_string()),
        contact_id: Some(contact.id),
    })
    .await?;
    let open_monitor = process_monitoring::enable(w.firm.id, w.admin.id, &open, "fake").await?;
    process_monitoring::enable(w.firm.id, w.admin.id, &sealed, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("o-1", 1_790_000_000, "Andamento público"));
    fake.add(OTHER_DIGITS, movement("s-1", 1_790_000_000, SECRET_TEXT));
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;
    // Sealed after it was monitored (a sealed case cannot be enabled any more): its movements stay out of the export.
    sealed.seal(w.admin.id).await?;

    let package = build_contact_export_package(w.firm.id, contact.id).await?;
    assert_eq!(package.process_movements.len(), 1);
    assert_eq!(package.process_movements[0].description, "Andamento público");

    // Member removal: the user references on monitors and movements are cut, the rows stay.
    let m = db::query!("SELECT id, revision FROM process_movements WHERE monitor_id = {open_monitor}")
        .select_as::<(i64, i64)>()
        .await?
        .remove(0);
    // First sync imports as lida; a triage records the actor.
    process_monitoring::handle_movement(w.firm.id, open.id, w.admin.id, m.0, m.1, Handling::Triage).await?;
    with_erasure(async || process_monitoring::pseudonymize_member_in(w.firm.id, w.admin.id).await).await?;
    let left = db::query!(
        "SELECT count(*) FROM process_movements WHERE triaged_by_user_id IS NOT NULL OR read_by_user_id IS NOT NULL"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(left, Some(0));
    let creators = db::query!("SELECT count(*) FROM process_monitors WHERE created_by_user_id IS NOT NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(creators, Some(0));
    Ok(())
}

#[laravel::test]
async fn archiving_a_case_for_good_erases_its_monitor_and_movements(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("m-1", 1_790_000_000, "Despacho"));
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;

    let today = retention::today()?;
    // Not yet archived for good: nothing is purged.
    retention::purge_case(today, &legal_case).await?;
    assert_eq!(movement_count(id, "lida").await?, 1);

    let closed = today.checked_sub(jiff_years(6)).expect("date");
    db::query!("UPDATE legal_cases SET status = 'archived', closed_on = {closed} WHERE id = {legal_case.id}")
        .update()
        .await?;
    let archived = LegalCase::find_or_fail(legal_case.id).await?;
    retention::purge_case(today, &archived).await?;
    let monitors = db::query!("SELECT count(*) FROM process_monitors WHERE legal_case_id = {legal_case.id}")
        .scalar::<i64>()
        .await?;
    let movements = db::query!("SELECT count(*) FROM process_movements WHERE monitor_id = {id}")
        .scalar::<i64>()
        .await?;
    assert_eq!((monitors, movements), (Some(0), Some(0)));
    Ok(())
}

fn jiff_years(years: i64) -> laravel::time::Span {
    use laravel::time::ToSpan;
    years.years()
}

fn with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", "0123456789abcdef0123456789abcdef")
        .create()
}

#[laravel::test(app = with_previous_key)]
async fn key_rotation_rewraps_the_cnj_and_the_movement_text(app: Application) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypted, Encrypter};

    let w = world(&app).await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let old = Encrypter::new("0123456789abcdef0123456789abcdef", Cipher::Aes256Cbc)?;
    let cnj = old.encrypt_string(CNJ_DIGITS)?;
    let monitor_id = db::query!(
        "INSERT INTO process_monitors (firm_id, legal_case_id, cnj_number_encrypted, tribunal, provider)
            VALUES ({w.firm.id}, {legal_case.id}, {cnj}, '8.26', 'fake') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("monitor");
    let text = old.encrypt_string(SECRET_TEXT)?;
    let digest = "a".repeat(64);
    db::query!(
        "INSERT INTO process_movements (firm_id, monitor_id, source, source_movement_id, occurred_at, description_encrypted, raw_sha256)
            VALUES ({w.firm.id}, {monitor_id}, 'fake', 'old-1', now(), {text}, {digest})"
    )
    .statement()
    .await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let cnj = db::query!("SELECT cnj_number_encrypted FROM process_monitors WHERE id = {monitor_id}")
        .select_as::<(Encrypted<String>,)>()
        .await?
        .remove(0)
        .0;
    let text = db::query!("SELECT description_encrypted FROM process_movements WHERE monitor_id = {monitor_id}")
        .select_as::<(Encrypted<String>,)>()
        .await?
        .remove(0)
        .0;
    assert!(!cnj.uses_previous_key() && !text.uses_previous_key());
    assert_eq!(cnj.as_str(), CNJ_DIGITS);
    assert_eq!(text.as_str(), SECRET_TEXT);
    // Still decryptable by the sweep after rotation: the digest column is untouched.
    let kept = db::query!("SELECT raw_sha256 FROM process_movements WHERE monitor_id = {monitor_id}")
        .scalar::<String>()
        .await?;
    assert_eq!(kept, Some(digest));
    Ok(())
}

// --- Source guards -----------------------------------------------------------------------------------------------------

#[test]
fn llm_scanned_paths_never_touch_movements_and_the_module_has_no_llm_or_datajud_code() {
    use std::fs;
    use std::path::PathBuf;

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // Movement text must stay out of every path the LLM guard scans (it is only reachable through the case page).
    for dir in [
        "src/services/rag",
        "src/services/agent_routing",
        "src/services/agent_runtime",
        "src/services/whatsapp",
        "src/services/channel_capture",
    ] {
        let mut stack = vec![root.join(dir)];
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                stack.extend(fs::read_dir(&path).expect("dir").flatten().map(|e| e.path()));
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let content = fs::read_to_string(&path).expect("read");
                assert!(
                    !content.contains("process_movements"),
                    "{} reads movements",
                    path.display()
                );
            }
        }
    }
    // The module itself never calls an LLM, never scrapes and has no DataJud adapter.
    for entry in fs::read_dir(root.join("src/services/process_monitoring"))
        .expect("module")
        .flatten()
    {
        let content = fs::read_to_string(entry.path()).expect("read");
        for forbidden in ["agents::", "Gemini", "datajud", "api_publica"] {
            assert!(
                !content.contains(forbidden),
                "{} mentions {forbidden}",
                entry.path().display()
            );
        }
    }
    let agents = fs::read_dir(root.join("src/services/agents")).expect("agents").count();
    assert_eq!(agents, 2, "src/services/agents stays exactly 2 files");
}

#[laravel::test]
async fn the_status_list_keeps_every_monitor_even_past_five_hundred_cases(app: Application) -> laravel::Result<()> {
    let w = world(&app).await?;
    // 505 newer-or-older filler cases the admin can see; the monitored case is the last one created.
    for index in 0..505 {
        create!(LegalCase::factory() { firm_id: w.firm.id, title: format!("Filler {index}") }).await?;
    }
    let monitored = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &monitored, "fake").await?;

    let views = process_monitoring::monitors_visible_to(w.admin.id, w.firm.id).await?;
    assert_eq!(views.len(), 1);
    assert_eq!(views[0].id, id);
    assert!(
        process_monitoring::monitors_visible_to(w.colaborador.id, w.firm.id)
            .await?
            .len()
            <= 1
    );
    Ok(())
}
