use super::*;

// --- Enabling ---------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn enabling_seals_the_cnj_and_is_an_atomic_upsert(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
async fn extrajudicial_and_unnumbered_cases_cannot_be_monitored(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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

async fn first_sweep_baselines_history(
    w: &World,
    id: i64,
    fake: &FakeProcessDataSource,
    limiter: &ProviderLimiter,
) -> laravel::Result<()> {
    // First check: the history is a baseline (lida) and nobody is notified.
    let report = Box::pin(process_monitoring::sweep(fake, limiter)).await?;
    assert_eq!((report.checked, report.new_movements, report.notified), (1, 1, 0));
    assert_eq!(movement_count(id, "lida").await?, 1);
    assert!(notifications(w.lawyer.id).await?.is_empty());

    // Checked within the last 20 hours: not due again.
    assert_eq!(Box::pin(process_monitoring::sweep(fake, limiter)).await?.checked, 0);
    Ok(())
}

async fn new_movement_notifies_lawyer_once(
    w: &World,
    id: i64,
    fake: &FakeProcessDataSource,
    limiter: &ProviderLimiter,
) -> laravel::Result<()> {
    // A new movement appears: one nova row and one notification to the responsible lawyer.
    fake.add(CNJ_DIGITS, movement("m-2", 1_790_100_000, "Conclusos para despacho"));
    make_due(id).await?;
    let report = Box::pin(process_monitoring::sweep(fake, limiter)).await?;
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
    Ok(())
}

async fn replay_inserts_nothing(
    w: &World,
    id: i64,
    legal_case: &LegalCase,
    fake: &FakeProcessDataSource,
    limiter: &ProviderLimiter,
) -> laravel::Result<()> {
    // Replaying the same answer inserts nothing and notifies nobody (ON CONFLICT DO NOTHING).
    make_due(id).await?;
    let report = Box::pin(process_monitoring::sweep(fake, limiter)).await?;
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
async fn the_sweep_upserts_idempotently_and_notifies_only_new_movements(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(
        CNJ_DIGITS,
        movement("m-1", 1_790_000_000, "Petição inicial distribuída"),
    );
    let (limiter, _) = limiter();

    first_sweep_baselines_history(&w, id, &fake, &limiter).await?;
    new_movement_notifies_lawyer_once(&w, id, &fake, &limiter).await?;
    replay_inserts_nothing(&w, id, &legal_case, &fake, &limiter).await?;
    Ok(())
}

#[laravel::test]
async fn the_provider_receives_only_the_cnj_number_and_the_court(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
async fn movement_text_is_sealed_at_rest(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
async fn failures_store_a_code_only_and_the_sweep_continues(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
async fn the_first_429_ends_the_run_and_pauses_the_provider(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
async fn inactive_monitors_and_other_providers_are_skipped(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
async fn without_a_configured_key_monitoring_is_disabled(_: Application) -> laravel::Result<()> {
    let laravel_config = laravel::config();
    let config = laravel_config.section::<app::config::services::ProcessMonitoring>();
    let none = process_monitoring::ProcessSourceOverride::default();
    assert!(process_monitoring::resolve_source(&none, config)?.is_none());
    Ok(())
}

// --- Sealed cases and tenancy -----------------------------------------------------------------------------------------

async fn seal_for_outsider(w: &World, sealed: &mut LegalCase) -> laravel::Result<(usize, usize)> {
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
    Ok((lawyer_before, admin_before))
}

async fn assert_sealed_skipped_by_sweep(
    w: &World,
    id: i64,
    sealed: &LegalCase,
    fake: &FakeProcessDataSource,
    limiter: &ProviderLimiter,
) -> laravel::Result<()> {
    // Sealed cases are never monitored (ADR 0073 amendment): enabling is refused with the generic error, and the sweep
    // skips the monitor that already existed, so the CNJ number never reaches the provider again.
    let refused = process_monitoring::enable(w.firm.id, w.admin.id, sealed, "fake").await;
    assert!(refused.is_err());
    let before = movement_count(id, "nova").await? + movement_count(id, "lida").await?;
    fake.add(CNJ_DIGITS, movement("s-3", 1_790_200_000, "Despacho depois do sigilo"));
    make_due(id).await?;
    let report = Box::pin(process_monitoring::sweep(fake, limiter)).await?;
    assert_eq!(report.checked, 0);
    assert_eq!(
        movement_count(id, "nova").await? + movement_count(id, "lida").await?,
        before
    );
    Ok(())
}

async fn assert_other_case_sealed_refused(w: &World) -> laravel::Result<()> {
    let other = case(w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    let mut other_sealed = other.clone();
    other_sealed.seal(w.admin.id).await?;
    assert!(
        process_monitoring::enable(w.firm.id, w.admin.id, &other_sealed, "fake")
            .await
            .is_err()
    );
    let candidates = process_monitoring::candidate_cases(w.admin.id, w.firm.id).await?;
    assert!(candidates.iter().all(|(case_id, _)| *case_id != other_sealed.id));
    Ok(())
}

async fn assert_no_notifications_after_seal(
    w: &World,
    lawyer_before: usize,
    admin_before: usize,
) -> laravel::Result<()> {
    // Nobody was notified after the seal, and no title leaks.
    assert_eq!(notifications(w.lawyer.id).await?.len(), lawyer_before);
    let sent = notifications(w.admin.id).await?;
    assert_eq!(sent.len(), admin_before);
    assert!(sent.iter().all(|(_, body)| !body.contains("sigiloso")));
    Ok(())
}

async fn assert_routes_hidden_outside_allow_list(
    app: &Application,
    w: &World,
    sealed: &LegalCase,
    id: i64,
) -> laravel::Result<()> {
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
async fn a_sealed_case_is_not_monitored_and_stays_hidden_from_users_outside_its_allow_list(
    app: Application,
) -> laravel::Result<()> {
    let w = world().await?;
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

    let (lawyer_before, admin_before) = seal_for_outsider(&w, &mut sealed).await?;
    assert_sealed_skipped_by_sweep(&w, id, &sealed, &fake, &limiter).await?;
    assert_other_case_sealed_refused(&w).await?;
    assert_no_notifications_after_seal(&w, lawyer_before, admin_before).await?;
    assert_routes_hidden_outside_allow_list(&app, &w, &sealed, id).await?;
    Ok(())
}

async fn foreign_firm_admin() -> laravel::Result<(Firm, User)> {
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
    Ok((firm_b, admin_b))
}

async fn assert_foreign_admin_404(
    app: &Application,
    id: i64,
    legal_case: &LegalCase,
    admin_b: &User,
) -> laravel::Result<()> {
    let (_, revision) = monitor_of(legal_case.id).await?;
    app.post(format!("/erp/juridico/monitoramento/{id}/desativar"))
        .acting_as(admin_b)
        .form([("revision", revision.to_string())])
        .await
        .assert_status(404);
    app.post("/erp/juridico/monitoramento")
        .acting_as(admin_b)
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
    .acting_as(admin_b)
    .form([("revision", "1")])
    .await
    .assert_status(404);
    Ok(())
}

#[laravel::test]
async fn another_firms_admin_gets_a_404_for_every_route(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let id = process_monitoring::enable(w.firm.id, w.admin.id, &legal_case, "fake").await?;
    let fake = FakeProcessDataSource::new();
    fake.add(CNJ_DIGITS, movement("m-1", 1_790_000_000, "Despacho"));
    let (limiter, _) = limiter();
    Box::pin(process_monitoring::sweep(&*fake, &limiter)).await?;

    let (firm_b, admin_b) = foreign_firm_admin().await?;
    assert_foreign_admin_404(&app, id, &legal_case, &admin_b).await?;

    // The other firm's page lists nothing of ours.
    let rows = process_monitoring::monitors_visible_to(admin_b.id, firm_b.id).await?;
    assert!(rows.is_empty());
    Ok(())
}
