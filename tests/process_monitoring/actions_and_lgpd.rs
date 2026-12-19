use super::*;

// --- Stale tabs and the movement state machine --------------------------------------------------------------------------

#[laravel::test]
async fn movement_actions_check_the_revision_and_follow_the_one_way_machine(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
    let w = world().await?;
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

async fn seed_contact_with_cases(w: &World) -> laravel::Result<(Contact, LegalCase, LegalCase)> {
    let contact = create!(Contact::factory() { firm_id: w.firm.id, name: "Maria Cliente" }).await?;
    let open = create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Caso aberto",
        case_number: Some(CASE_NUMBER.to_string()),
        contact_id: Some(contact.id),
    })
    .await?;
    let sealed = create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Caso sigiloso",
        case_number: Some(OTHER_CASE_NUMBER.to_string()),
        contact_id: Some(contact.id),
    })
    .await?;
    Ok((contact, open, sealed))
}

async fn member_removal_cuts_references(w: &World, open: &LegalCase, open_monitor: i64) -> laravel::Result<()> {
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
async fn export_includes_only_non_sealed_cases_and_member_removal_cuts_references(
    _: Application,
) -> laravel::Result<()> {
    let w = world().await?;
    let (contact, open, mut sealed) = seed_contact_with_cases(&w).await?;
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

    member_removal_cuts_references(&w, &open, open_monitor).await?;
    Ok(())
}

#[laravel::test]
async fn archiving_a_case_for_good_erases_its_monitor_and_movements(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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

async fn seed_previous_key_rows(w: &World, legal_case: &LegalCase) -> laravel::Result<(i64, String)> {
    use laravel::crypt::{Cipher, Encrypter};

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
    Ok((monitor_id, digest))
}

#[laravel::test(app = with_previous_key)]
async fn key_rotation_rewraps_the_cnj_and_the_movement_text(app: Application) -> laravel::Result<()> {
    use laravel::crypt::Encrypted;

    let w = world().await?;
    let legal_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let (monitor_id, digest) = seed_previous_key_rows(&w, &legal_case).await?;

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

fn assert_no_movement_reads_under(root: &std::path::Path, dir: &str) {
    use std::fs;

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
        assert_no_movement_reads_under(&root, dir);
    }
    // The module itself never calls an LLM, never scrapes and has no DataJud adapter.
    let mut stack = vec![root.join("src/services/process_monitoring")];
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            stack.extend(fs::read_dir(&path).expect("module").flatten().map(|e| e.path()));
            continue;
        }
        let content = fs::read_to_string(&path).expect("read");
        for forbidden in ["agents::", "Gemini", "datajud", "api_publica"] {
            assert!(!content.contains(forbidden), "{} mentions {forbidden}", path.display());
        }
    }
    let agents = fs::read_dir(root.join("src/services/agents")).expect("agents").count();
    assert_eq!(agents, 2, "src/services/agents stays exactly 2 files");
}

#[laravel::test]
async fn the_status_list_keeps_every_monitor_even_past_five_hundred_cases(_: Application) -> laravel::Result<()> {
    let w = world().await?;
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
