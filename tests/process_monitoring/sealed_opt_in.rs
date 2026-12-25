use super::*;

use app::models::CaseMember;
use laravel::crypt::Encrypted;
use serde_json::json;

const OPT_IN_REASON: &str = "Cliente autorizou acompanhamento de andamentos pelo número CNJ.";

async fn sealed_case(w: &World, number: &str, responsible: &User) -> laravel::Result<LegalCase> {
    let mut lc = case(w, number, responsible).await?;
    lc.seal(w.admin.id).await?;
    LegalCase::find_or_fail(lc.id).await
}

async fn foreign_admin() -> laravel::Result<User> {
    let firm_b = create!(Firm::factory() { name: "Firma Externa", slug: "firma-externa-204" }).await?;
    let admin_b = create!(User::factory() { name: "Admin Externo", email: "admin-ext-204@outro.com.br" }).await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    Ok(admin_b)
}

async fn post_opt_in_and_revoke(app: &Application, user: &User, case_id: i64, revision: i64, expected_status: u16) {
    let auth_url = format!("/erp/juridico/cases/{case_id}/monitoramento-sigiloso/autorizar");
    let rev_url = format!("/erp/juridico/cases/{case_id}/monitoramento-sigiloso/revogar");
    app.post(&auth_url)
        .acting_as(user)
        .json(json!({ "reason": OPT_IN_REASON, "revision": revision }))
        .await
        .assert_status(expected_status);
    app.post(&rev_url)
        .acting_as(user)
        .json(json!({ "revision": revision }))
        .await
        .assert_status(expected_status);
}

#[laravel::test]
async fn non_admin_gets_403_on_visible_sealed_case_and_404_on_hidden_or_foreign_case(
    app: Application,
) -> laravel::Result<()> {
    let w = world().await?;
    let lc = sealed_case(&w, CASE_NUMBER, &w.lawyer).await?;

    // Lawyer is on the allow-list (visible sealed case) and has monitoramento.gerir, but is not Administrator -> 403.
    post_opt_in_and_revoke(&app, &w.lawyer, lc.id, lc.revision, 403).await;

    // Remove lawyer from allow-list -> strict seal hides case -> uniform 404.
    db::query!("DELETE FROM case_members WHERE legal_case_id = {lc.id} AND user_id = {w.lawyer.id}")
        .delete()
        .await?;
    post_opt_in_and_revoke(&app, &w.lawyer, lc.id, lc.revision, 404).await;

    // Foreign firm Administrator -> uniform 404.
    let admin_b = foreign_admin().await?;
    post_opt_in_and_revoke(&app, &admin_b, lc.id, lc.revision, 404).await;
    Ok(())
}

#[laravel::test]
async fn admin_opt_in_validates_reason_revision_and_encrypts_reason(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let lc = sealed_case(&w, CASE_NUMBER, &w.lawyer).await?;
    let auth_url = format!("/erp/juridico/cases/{}/monitoramento-sigiloso/autorizar", lc.id);

    app.post(&auth_url)
        .acting_as(&w.admin)
        .json(json!({ "reason": "  ok ", "revision": lc.revision }))
        .await
        .assert_status(422);
    app.post(&auth_url)
        .acting_as(&w.admin)
        .json(json!({ "reason": OPT_IN_REASON, "revision": lc.revision + 5 }))
        .await
        .assert_status(409);

    let public_case = case(&w, OTHER_CASE_NUMBER, &w.lawyer).await?;
    app.post(format!(
        "/erp/juridico/cases/{}/monitoramento-sigiloso/autorizar",
        public_case.id
    ))
    .acting_as(&w.admin)
    .json(json!({ "reason": OPT_IN_REASON, "revision": public_case.revision }))
    .await
    .assert_status(422);

    app.post(&auth_url)
        .acting_as(&w.admin)
        .json(json!({ "reason": OPT_IN_REASON, "revision": lc.revision }))
        .await
        .assert_status(302);
    assert_opt_in_persisted_and_audited(&w, lc.id).await
}

async fn assert_opt_in_persisted_and_audited(w: &World, case_id: i64) -> laravel::Result<()> {
    let raw_reason = db::query!("SELECT sealed_monitoring_reason_encrypted FROM legal_cases WHERE id = {case_id}")
        .scalar::<String>()
        .await?
        .expect("encrypted reason");
    assert!(!raw_reason.contains("CNJ"), "reason must be encrypted at rest");

    let refreshed = LegalCase::find_or_fail(case_id).await?;
    assert!(refreshed.sealed_monitoring_opted_in);
    assert_eq!(refreshed.sealed_monitoring_opted_in_by, Some(w.admin.id));
    assert!(refreshed.sealed_monitoring_opted_in_at.is_some());
    assert_eq!(
        refreshed
            .sealed_monitoring_reason_encrypted
            .read("legal_cases", case_id)
            .unwrap()
            .map(String::as_str),
        Some(OPT_IN_REASON)
    );

    let meta = db::query!(
        "SELECT metadata::text FROM activity_log
            WHERE firm_id = {w.firm.id} AND user_id = {w.admin.id}
                AND action = 'process_monitor.sealed_opt_in_granted' AND subject_id = {case_id}"
    )
    .scalar::<String>()
    .await?
    .expect("audit entry");
    assert!(!meta.contains("CNJ") && !meta.contains(CASE_NUMBER));
    Ok(())
}

async fn setup_opted_in_sealed_monitor(
    app: &Application,
    w: &World,
) -> laravel::Result<(LegalCase, i64, Arc<FakeProcessDataSource>, ProviderLimiter)> {
    let lc = sealed_case(w, CASE_NUMBER, &w.lawyer).await?;
    // Remove lawyer from allow-list so we can verify zero notifications to outsiders.
    db::query!("DELETE FROM case_members WHERE legal_case_id = {lc.id} AND user_id = {w.lawyer.id}")
        .delete()
        .await?;
    CaseMember::add(w.firm.id, lc.id, w.admin.id, Some(w.admin.id)).await?;

    let auth_url = format!("/erp/juridico/cases/{}/monitoramento-sigiloso/autorizar", lc.id);
    app.post(&auth_url)
        .acting_as(&w.admin)
        .json(json!({ "reason": OPT_IN_REASON, "revision": lc.revision }))
        .await
        .assert_status(302);

    let opted = LegalCase::find_or_fail(lc.id).await?;
    let candidates = process_monitoring::candidate_cases(w.admin.id, w.firm.id).await?;
    let found = candidates
        .iter()
        .find(|c| c.id == opted.id)
        .expect("opted-in candidate");
    assert!(found.is_sealed && found.sealed_monitoring_opted_in);

    let monitor_id = process_monitoring::enable(w.firm.id, w.admin.id, &opted, "fake").await?;
    let monitors = process_monitoring::monitors_visible_to(w.admin.id, w.firm.id).await?;
    assert!(monitors[0].is_sealed && monitors[0].sealed_monitoring_opted_in);

    let fake = FakeProcessDataSource::new();
    let (lim, _) = limiter();
    Ok((opted, monitor_id, fake, lim))
}

#[laravel::test]
async fn opted_in_sealed_case_sweeps_cnj_only_and_revocation_deactivates_monitor(
    app: Application,
) -> laravel::Result<()> {
    let w = world().await?;
    let (opted, monitor_id, fake, lim) = setup_opted_in_sealed_monitor(&app, &w).await?;

    // Baseline sweep sends only CNJ digits and tribunal.
    fake.add(CNJ_DIGITS, movement("sm-1", 1_790_000_000, SECRET_TEXT));
    let first = Box::pin(process_monitoring::sweep(&*fake, &lim)).await?;
    assert_eq!((first.checked, first.new_movements, first.notified), (1, 1, 0));
    assert_eq!(fake.queries().len(), 1);
    assert_eq!(fake.queries()[0].cnj_digits, CNJ_DIGITS);
    assert_eq!(fake.queries()[0].tribunal, "8.26");

    // Second sweep imports encrypted movement and notifies only visible admin, not outsider lawyer.
    fake.add(CNJ_DIGITS, movement("sm-2", 1_790_100_000, "Despacho sigiloso"));
    make_due(monitor_id).await?;
    let second = Box::pin(process_monitoring::sweep(&*fake, &lim)).await?;
    assert_eq!((second.checked, second.new_movements, second.notified), (1, 1, 1));
    assert!(notifications(w.lawyer.id).await?.is_empty());
    let admin_notes = notifications(w.admin.id).await?;
    assert_eq!(admin_notes.len(), 1);
    assert!(!admin_notes[0].1.contains("Despacho"));

    assert_revocation_deactivates_and_stops_sweep(&app, &w, &opted, monitor_id, &fake, &lim).await
}

async fn assert_revocation_deactivates_and_stops_sweep(
    app: &Application,
    w: &World,
    opted: &LegalCase,
    monitor_id: i64,
    fake: &FakeProcessDataSource,
    lim: &ProviderLimiter,
) -> laravel::Result<()> {
    let url = format!("/erp/juridico/cases/{}/monitoramento-sigiloso/revogar", opted.id);
    app.post(&url)
        .acting_as(&w.admin)
        .json(json!({ "reason": "Encerrar monitoramento externo.", "revision": opted.revision }))
        .await
        .assert_status(302);

    assert_revocation_persisted(w, opted.id, monitor_id).await?;
    make_due(monitor_id).await?;
    let after = Box::pin(process_monitoring::sweep(fake, lim)).await?;
    assert_eq!(after.checked, 0);
    Ok(())
}

async fn assert_revocation_persisted(w: &World, case_id: i64, monitor_id: i64) -> laravel::Result<()> {
    let active = db::query!("SELECT active FROM process_monitors WHERE id = {monitor_id}")
        .scalar::<bool>()
        .await?;
    assert_eq!(active, Some(false), "revoking must deactivate the monitor immediately");
    let refreshed = LegalCase::find_or_fail(case_id).await?;
    assert!(!refreshed.sealed_monitoring_opted_in && refreshed.sealed_monitoring_revoked_at.is_some());
    assert_eq!(refreshed.sealed_monitoring_revoked_by, Some(w.admin.id));

    let meta = db::query!(
        "SELECT metadata::text FROM activity_log
            WHERE firm_id = {w.firm.id} AND user_id = {w.admin.id}
                AND action = 'process_monitor.sealed_opt_in_revoked' AND subject_id = {case_id}"
    )
    .scalar::<String>()
    .await?
    .expect("revocation audit");
    assert!(meta.contains("\"monitor_deactivated\":true"));
    Ok(())
}

#[laravel::test]
async fn sealing_a_monitored_case_pauses_sweep_until_admin_opts_in(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let mut lc = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let monitor_id = process_monitoring::enable(w.firm.id, w.admin.id, &lc, "fake").await?;
    let fake = FakeProcessDataSource::new();
    let (lim, _) = limiter();

    fake.add(CNJ_DIGITS, movement("p-1", 1_790_000_000, "Inicial"));
    assert_eq!(Box::pin(process_monitoring::sweep(&*fake, &lim)).await?.checked, 1);

    // Seal the case: opted_in is false so sweep stops polling it.
    lc.seal(w.admin.id).await?;
    make_due(monitor_id).await?;
    fake.add(CNJ_DIGITS, movement("p-2", 1_790_100_000, "Após sigilo"));
    assert_eq!(Box::pin(process_monitoring::sweep(&*fake, &lim)).await?.checked, 0);

    // Admin explicitly opts in: sweep resumes and imports the new movement.
    let sealed = LegalCase::find_or_fail(lc.id).await?;
    process_monitoring::grant_sealed_opt_in(w.firm.id, w.admin.id, sealed.id, OPT_IN_REASON, sealed.revision).await?;
    let resumed = Box::pin(process_monitoring::sweep(&*fake, &lim)).await?;
    assert_eq!((resumed.checked, resumed.new_movements), (1, 1));
    Ok(())
}

fn with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", "0123456789abcdef0123456789abcdef")
        .create()
}

#[laravel::test(app = with_previous_key)]
async fn key_rotation_rewraps_sealed_monitoring_reason(app: Application) -> laravel::Result<()> {
    use laravel::crypt::{Cipher, Encrypter};

    let w = world().await?;
    let lc = sealed_case(&w, CASE_NUMBER, &w.lawyer).await?;
    let old = Encrypter::new("0123456789abcdef0123456789abcdef", Cipher::Aes256Cbc)?;
    let old_reason = old.encrypt_string(OPT_IN_REASON)?;
    db::query!(
        "UPDATE legal_cases
            SET sealed_monitoring_opted_in = TRUE,
                sealed_monitoring_opted_in_at = now(),
                sealed_monitoring_opted_in_by = {w.admin.id},
                sealed_monitoring_reason_encrypted = {old_reason}
            WHERE id = {lc.id}"
    )
    .update()
    .await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let rotated = db::query!("SELECT sealed_monitoring_reason_encrypted FROM legal_cases WHERE id = {lc.id}")
        .select_as::<(Encrypted<String>,)>()
        .await?
        .remove(0)
        .0;
    assert!(!rotated.uses_previous_key());
    assert_eq!(rotated.as_str(), OPT_IN_REASON);
    Ok(())
}

#[laravel::test]
async fn member_removal_nulls_sealed_monitoring_actor_columns(_: Application) -> laravel::Result<()> {
    let w = world().await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let second_admin =
        create!(User::factory() { name: "Admin Dois", email: "admin2-204@gammarogoncalves.com.br" }).await?;
    let membership = create!(FirmUser {
        firm_id: w.firm.id,
        user_id: second_admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let lc = sealed_case(&w, CASE_NUMBER, &w.lawyer).await?;
    process_monitoring::grant_sealed_opt_in(w.firm.id, second_admin.id, lc.id, OPT_IN_REASON, lc.revision).await?;
    let opted = LegalCase::find_or_fail(lc.id).await?;
    process_monitoring::revoke_sealed_opt_in(w.firm.id, second_admin.id, opted.id, None, opted.revision).await?;

    app::services::member_removal::remove(membership.user_id, &membership, &Default::default()).await?;

    let refreshed = LegalCase::find_or_fail(lc.id).await?;
    assert_eq!(refreshed.sealed_monitoring_opted_in_by, None);
    assert_eq!(refreshed.sealed_monitoring_revoked_by, None);
    Ok(())
}

#[laravel::test]
async fn revoking_non_sealed_judicial_case_returns_422_and_preserves_monitor(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let public_case = case(&w, CASE_NUMBER, &w.lawyer).await?;
    let monitor_id = process_monitoring::enable(w.firm.id, w.admin.id, &public_case, "fake").await?;

    let rev_url = format!("/erp/juridico/cases/{}/monitoramento-sigiloso/revogar", public_case.id);
    app.post(&rev_url)
        .acting_as(&w.admin)
        .json(json!({ "revision": public_case.revision }))
        .await
        .assert_status(422);

    let active = db::query!("SELECT active FROM process_monitors WHERE id = {monitor_id}")
        .scalar::<bool>()
        .await?;
    assert_eq!(
        active,
        Some(true),
        "public monitor must stay active after rejected revoke"
    );
    Ok(())
}

#[laravel::test]
async fn replaying_revoke_on_already_revoked_sealed_case_returns_409(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let lc = sealed_case(&w, CASE_NUMBER, &w.lawyer).await?;
    let rev_url = format!("/erp/juridico/cases/{}/monitoramento-sigiloso/revogar", lc.id);

    // Revoking before any opt-in was granted -> 409.
    app.post(&rev_url)
        .acting_as(&w.admin)
        .json(json!({ "revision": lc.revision }))
        .await
        .assert_status(409);

    // Grant then revoke once -> 302, replay with updated revision -> 409.
    process_monitoring::grant_sealed_opt_in(w.firm.id, w.admin.id, lc.id, OPT_IN_REASON, lc.revision).await?;
    let opted = LegalCase::find_or_fail(lc.id).await?;
    app.post(&rev_url)
        .acting_as(&w.admin)
        .json(json!({ "revision": opted.revision }))
        .await
        .assert_status(302);

    let revoked = LegalCase::find_or_fail(lc.id).await?;
    app.post(&rev_url)
        .acting_as(&w.admin)
        .json(json!({ "revision": revoked.revision }))
        .await
        .assert_status(409);
    Ok(())
}

#[laravel::test]
async fn authorizing_non_judicial_sealed_case_returns_422(app: Application) -> laravel::Result<()> {
    let w = world().await?;
    let mut extra = create!(LegalCase::factory() {
        firm_id: w.firm.id,
        title: "Procedimento extrajudicial sigiloso",
        case_type: "extrajudicial",
        responsible_user_id: Some(w.lawyer.id),
    })
    .await?;
    extra.seal(w.admin.id).await?;
    let sealed_extra = LegalCase::find_or_fail(extra.id).await?;

    let auth_url = format!(
        "/erp/juridico/cases/{}/monitoramento-sigiloso/autorizar",
        sealed_extra.id
    );
    app.post(&auth_url)
        .acting_as(&w.admin)
        .json(json!({ "reason": OPT_IN_REASON, "revision": sealed_extra.revision }))
        .await
        .assert_status(422);
    Ok(())
}
