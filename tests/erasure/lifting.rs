use super::{DECISION, Fixture, TITLE, fixture, logs};
use app::models::legal_case::CaseText;
use app::models::{CaseMember, FirmUser, LegalCase, Profile, User};
use app::services::retention;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};
use serde_json::json;

fn lift_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/levantamento-sigilo")
}

fn release_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/liberacao")
}

fn case_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}")
}

#[laravel::test]
async fn lifting_records_the_decision_and_release_needs_a_confirmation(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    assert_lift_is_recorded(&app, &f).await?;
    assert_release_needs_confirmation(&app, &f).await?;
    assert_release_by_second_admin(&app, &f).await
}

/// Releasing before the lifting is refused; the lifting records its date and decision, and the case stays sealed.
async fn assert_lift_is_recorded(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.post(release_path(f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("confirm", "1")])
        .await
        .assert_status(409);

    app.post(lift_path(f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("lifted_on", "2026-11-30"), ("decision", DECISION)])
        .await
        .assert_redirect();

    // The date and the decision are recorded; the case is still sealed and the allow-list still applies.
    let case = LegalCase::find_or_fail(f.sealed.id).await?;
    assert!(case.is_sealed);
    assert_eq!(case.secrecy_lifted_on, Some(civil::date(2026, 11, 30)));
    let case_id = case.id;
    let decision = case.secrecy_lift_decision.read("legal_cases", case_id);
    assert_eq!(decision, Ok(Some(&DECISION.to_string())));
    let raw: Option<String> = db::query!("SELECT secrecy_lift_decision FROM legal_cases WHERE id = {case_id}")
        .scalar()
        .await?;
    assert!(!raw.expect("stored").contains("fls. 212"), "stored encrypted");
    app.get(case_path(f.sealed.id))
        .acting_as(&f.outsider)
        .await
        .assert_not_found();
    let lifted = logs("legal_case.secrecy_lifted").await?;
    assert_eq!(lifted[0].metadata, json!({ "lifted_on": "2026-11-30" }));
    app.get(case_path(f.sealed.id))
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .equals("confidentiality.secrecy_lifted_on", "2026-11-30")
        .equals("confidentiality.can_lift_secrecy", true);
    Ok(())
}

/// Without the confirmation, nothing changes.
async fn assert_release_needs_confirmation(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.post(release_path(f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("confirm", "")])
        .await
        .assert_invalid(&["confirm"]);
    assert!(LegalCase::find_or_fail(f.sealed.id).await?.is_sealed);
    Ok(())
}

/// Another administrator of the firm, who may release the case.
async fn seed_second_admin(f: &Fixture) -> laravel::Result<User> {
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    let second_admin = create!(User::factory() {
        name: "Segundo Admin".to_string(),
        email: "admin2@gammarogoncalves.com.br".to_string(),
    })
    .await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: second_admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok(second_admin)
}

/// A second administrator releases the case: the allow-list stays and each step is logged once.
async fn assert_release_by_second_admin(app: &Application, f: &Fixture) -> laravel::Result<()> {
    let second_admin = seed_second_admin(f).await?;
    app.post(release_path(f.sealed.id))
        .acting_as(&second_admin)
        .form([("confirm", "1")])
        .await
        .assert_redirect();

    let case = LegalCase::find_or_fail(f.sealed.id).await?;
    assert!(!case.is_sealed);
    assert!(!case.strict_seal);
    assert_eq!(case.title, TITLE);
    assert_eq!(case.secrecy_lifted_on, Some(civil::date(2026, 11, 30)));
    // The allow-list rows stay, so sealing again restores them.
    assert!(CaseMember::is_member(case.id, f.admin_a.id).await?);
    app.get(case_path(f.sealed.id)).acting_as(&f.outsider).await.assert_ok();
    for action in [
        "legal_case.unsealed",
        "legal_case.released",
        "legal_case.strict_seal_disabled",
    ] {
        assert_eq!(logs(action).await?.len(), 1, "{action}");
    }

    // Sealing again starts a new secrecy.
    let mut case = case;
    case.seal(f.admin_a.id).await?;
    assert!(LegalCase::find_or_fail(case.id).await?.secrecy_lifted_on.is_none());
    Ok(())
}

#[laravel::test]
async fn lifting_is_guarded_and_validated(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    assert_lift_is_guarded(&app, &f).await?;
    assert_lift_is_validated(&app, &f).await
}

/// Outsiders and other firms get 404, a listed lawyer without the sealed permission gets 403, and an
/// unsealed case has nothing to lift.
async fn assert_lift_is_guarded(app: &Application, f: &Fixture) -> laravel::Result<()> {
    // Not on the allow-list (and not a partner): 404. Another firm: 404.
    for user in [&f.outsider, &f.admin_b] {
        app.post(lift_path(f.sealed.id))
            .acting_as(user)
            .form([("lifted_on", "2026-11-30"), ("decision", DECISION)])
            .await
            .assert_not_found();
        app.post(release_path(f.sealed.id))
            .acting_as(user)
            .form([("confirm", "1")])
            .await
            .assert_not_found();
    }
    // On the allow-list but without `law.cases.sealed.manage`: 403.
    CaseMember::add(f.firm_a.id, f.sealed.id, f.outsider.id, Some(f.admin_a.id)).await?;
    app.post(lift_path(f.sealed.id))
        .acting_as(&f.outsider)
        .form([("lifted_on", "2026-11-30"), ("decision", DECISION)])
        .await
        .assert_forbidden();
    // An unsealed case has nothing to lift.
    let plain = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;
    app.post(lift_path(plain.id))
        .acting_as(&f.admin_a)
        .form([("lifted_on", "2026-11-30"), ("decision", DECISION)])
        .await
        .assert_not_found();
    Ok(())
}

/// Date and decision are required, and the date can't be in the future.
async fn assert_lift_is_validated(app: &Application, f: &Fixture) -> laravel::Result<()> {
    app.post(lift_path(f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("lifted_on", ""), ("decision", "")])
        .await
        .assert_invalid(&["lifted_on", "decision"]);
    let tomorrow = retention::today()?.checked_add(1.day()).expect("date").to_string();
    app.post(lift_path(f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("lifted_on", tomorrow.as_str()), ("decision", DECISION)])
        .await
        .assert_invalid(&["lifted_on"]);
    assert!(LegalCase::find_or_fail(f.sealed.id).await?.secrecy_lifted_on.is_none());
    Ok(())
}

#[laravel::test]
async fn the_case_form_no_longer_unseals_directly(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

    app.put(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("case_type", "judicial"), ("title", TITLE), ("status", "active")])
        .await
        .assert_invalid(&["is_sealed"]);
    let case = LegalCase::find_or_fail(f.sealed.id).await?;
    assert!(case.is_sealed);
    assert_eq!(
        case.text(),
        CaseText {
            title: TITLE.to_string(),
            ..f.sealed.text()
        }
    );

    // Keeping it sealed still saves.
    app.put(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_a)
        .form([
            ("case_type", "judicial"),
            ("title", TITLE),
            ("status", "active"),
            ("is_sealed", "1"),
        ])
        .await
        .assert_redirect();

    Ok(())
}
