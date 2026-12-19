use super::{Fixture, assert_no_secret, fixture, make_strict, strict_url};
use app::models::LegalCase;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn only_someone_on_the_allow_list_may_turn_strict_secrecy_on(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

    assert_off_list_cannot_toggle(&app, &f).await?;
    assert_responsible_turns_strict_on(&app, &f).await?;
    assert_partner_turns_strict_off(&app, &f).await?;
    assert_panel_json_toggles(&app, &f).await?;

    // An unsealed case has no strict setting.
    let plain = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo comum",
    })
    .await?;
    app.put(strict_url(plain.id))
        .acting_as(&f.partner_in)
        .form([("strict", "1")])
        .await
        .assert_not_found();
    assert!(!LegalCase::find_or_fail(plain.id).await?.strict_seal);

    Ok(())
}

/// A partner who sees the case only through the partner exception can't lock it (nor lock others out), and someone
/// who can't see the case gets 404 as for any sealed case.
async fn assert_off_list_cannot_toggle(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.partner_out)
        .await
        .assert_inertia()
        .equals("confidentiality.strict_seal", false)
        .equals("confidentiality.can_manage_strict", false)
        .equals("confidentiality.strict_needs_membership", true);
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.partner_out)
        .form([("strict", "1")])
        .await
        .assert_forbidden();
    assert!(!LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);

    let response = app
        .put(strict_url(f.sealed.id))
        .acting_as(&f.associate)
        .form([("strict", "1")])
        .await;
    assert_no_secret(&response.text());
    response.assert_not_found();
    assert!(!LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);
    Ok(())
}

/// The responsible lawyer on the list may turn it on, without `law.cases.sealed.manage`, and the change is logged.
async fn assert_responsible_turns_strict_on(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.responsible)
        .await
        .assert_inertia()
        .equals("confidentiality.can_manage_strict", true);
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.responsible)
        .form([("strict", "1")])
        .await
        .assert_redirect();
    assert!(LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "legal_case.strict_seal_enabled",
            "subject_id": f.sealed.id,
            "user_id": f.responsible.id,
            "metadata": {},
        }),
    )
    .await;
    Ok(())
}

/// The partner off the list now gets 404 on the toggle too; the partner on it turns the flag off and it is logged.
async fn assert_partner_turns_strict_off(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.partner_out)
        .form([("strict", "0")])
        .await
        .assert_not_found();
    app.put(strict_url(f.sealed.id))
        .acting_as(&f.partner_in)
        .form([("strict", "0")])
        .await
        .assert_redirect();
    assert!(!LegalCase::find_or_fail(f.sealed.id).await?.strict_seal);
    app.assert_database_has(
        "activity_log",
        json!({
            "action": "legal_case.strict_seal_disabled",
            "subject_id": f.sealed.id,
            "user_id": f.partner_in.id,
            "metadata": {},
        }),
    )
    .await;
    Ok(())
}

/// Exactly what the panel sends: `router.put(url, { strict })` posts JSON with a real boolean.
async fn assert_panel_json_toggles(app: &Application, f: &Fixture) -> laravel::Result<()> {
    for strict in [true, false] {
        app.put(strict_url(f.sealed.id))
            .acting_as(&f.partner_in)
            .json(json!({ "strict": strict }))
            .await
            .assert_redirect();
        assert_eq!(LegalCase::find_or_fail(f.sealed.id).await?.strict_seal, strict);
    }
    Ok(())
}

#[laravel::test]
async fn unsealing_turns_strict_secrecy_off_and_logs_it(app: Application) -> laravel::Result<()> {
    let mut f = fixture().await?;
    make_strict(&mut f.sealed).await?;
    unseal_case(&app, &f).await?;

    let case = LegalCase::find_or_fail(f.sealed.id).await?;
    assert!(!case.is_sealed);
    assert!(!case.strict_seal);
    app.assert_database_has(
        "activity_log",
        json!({ "action": "legal_case.strict_seal_disabled", "subject_id": case.id, "metadata": {} }),
    )
    .await;
    assert_db_refuses_strict_unsealed(case.id).await;

    // Sealing again starts strict, as every newly sealed case (ADR 0017).
    let mut case = case;
    case.seal(f.partner_in.id).await?;
    assert!(LegalCase::find_or_fail(case.id).await?.strict_seal);

    Ok(())
}

/// Unsealing goes through lifting the secrecy and confirming the release (#105, #81 F6).
async fn unseal_case(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.post(format!("/erp/juridico/cases/{}/levantamento-sigilo", f.sealed.id))
        .acting_as(&f.partner_in)
        .form([
            ("lifted_on", "2026-11-30"),
            ("decision", "Decisão que levantou o sigilo"),
        ])
        .await
        .assert_redirect();
    app::services::sod::relax_rule(
        f.firm_a.id,
        f.partner_in.id,
        app::services::sod::SodRule::SecrecyLiftDecide,
        "Flexibilização para teste de sigilo estrito.",
    )
    .await?;
    app.post(format!("/erp/juridico/cases/{}/liberacao", f.sealed.id))
        .acting_as(&f.partner_in)
        .form([("confirm", "1")])
        .await
        .assert_redirect();
    Ok(())
}

/// The database refuses a strict flag on an unsealed case.
async fn assert_db_refuses_strict_unsealed(id: i64) {
    let refused = db::query!("UPDATE legal_cases SET strict_seal = true WHERE id = {id}")
        .statement()
        .await;
    assert!(refused.is_err(), "CHECK (NOT strict_seal OR is_sealed)");
}
