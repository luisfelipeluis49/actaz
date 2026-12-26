//! Court credentials vault (#28, AGENTS.md rule 3): encrypted at rest, revealed only on demand after the user's
//! password is confirmed, every reveal logged without the value, and sealed cases' credentials following the
//! case's allow-list.

use crate::common::encrypted::{PLACEHOLDER, lose, plain, stored, text};
use app::models::{ActivityLog, CourtCredential, Firm, FirmUser, LegalCase, Profile, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

const LOGIN: &str = "advogada.esaj.123";
const PASSWORD: &str = "S3nh@-do-Portal!";
const NOTES: &str = "Token A3 na gaveta 2";
/// Password of users created by `UserFactory` (`src/models/user.rs`), which the seeder uses.
const USER_PASSWORD: &str = "password";

struct Fixture {
    firm_a: Firm,
    admin_a: User,
    outsider: User,
    collaborator: User,
    admin_b: User,
}

async fn fixture() -> laravel::Result<Fixture> {
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");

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

    Ok(Fixture {
        firm_a,
        admin_a: user("admin@gammarogoncalves.com.br").await?,
        outsider: user("autonomo@gammarogoncalves.com.br").await?,
        collaborator: user("colaborador@gammarogoncalves.com.br").await?,
        admin_b,
    })
}

async fn user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn credential(firm_id: i64, legal_case_id: Option<i64>) -> laravel::Result<CourtCredential> {
    create!(CourtCredential {
        firm_id,
        legal_case_id,
        court_ref: Some("8.26".to_string()),
        portal_name: "e-SAJ TJSP",
        login: LOGIN.to_string(),
        password: PASSWORD.to_string(),
        notes: Some(NOTES.to_string()),
    })
    .await
}

fn assert_no_secret(body: &str) {
    for secret in [LOGIN, PASSWORD, NOTES] {
        assert!(!body.contains(secret), "credential value leaked");
    }
}

/// The raw row and the only activity log entry must not contain any credential value.
async fn assert_no_values_at_rest_or_in_log(stored: &CourtCredential) -> laravel::Result<()> {
    let id = stored.id;
    let raw: Vec<String> = db::query!(
        "SELECT login || '|' || password || '|' || COALESCE(notes, '') FROM court_credentials WHERE id = {id}"
    )
    .select_as::<String>()
    .await?;
    assert_no_secret(&raw.join(""));

    let logs = ActivityLog::query()
        .filter(ActivityLog::subject_type.eq("CourtCredential"))
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    assert_no_secret(&logs[0].metadata.to_string());
    Ok(())
}

#[laravel::test]
async fn storing_a_credential_encrypts_it_at_rest_and_logs_no_values(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

    app.post("/erp/juridico/cofre")
        .acting_as(&f.admin_a)
        .form([
            ("portal_name", "PJe TRT2"),
            ("court_ref", "5.02"),
            ("portal_login", LOGIN),
            ("portal_password", PASSWORD),
            ("portal_notes", NOTES),
        ])
        .await
        .assert_redirect();

    let stored = CourtCredential::query()
        .filter(CourtCredential::firm_id.eq(f.firm_a.id))
        .first()
        .await?
        .expect("credential");
    assert_eq!(text(&stored.login), LOGIN);
    assert_eq!(stored.court_ref.as_deref(), Some("5.02"));
    assert_no_secret(&format!("{stored:?}"));

    assert_no_values_at_rest_or_in_log(&stored).await?;

    Ok(())
}

#[laravel::test]
async fn the_vault_lists_labels_only(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    credential(f.firm_a.id, None).await?;
    credential(f.admin_b_firm(&app).await?, None).await?;

    let response = app.get("/erp/juridico/cofre").acting_as(&f.admin_a).await;
    assert_no_secret(&response.text());
    response
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Credentials/Index")
        .has_count("credentials", 1)
        .equals("credentials.0.portal_name", "e-SAJ TJSP")
        .missing("credentials.0.login")
        .missing("credentials.0.password");

    app.get("/erp/juridico/cofre")
        .acting_as(&f.collaborator)
        .await
        .assert_forbidden();

    Ok(())
}

impl Fixture {
    async fn admin_b_firm(&self, _app: &Application) -> laravel::Result<i64> {
        Ok(FirmUser::active_for_user(self.admin_b.id)
            .await?
            .expect("membership")
            .firm_id)
    }
}

/// A wrong password is rejected with no reveal logged.
async fn assert_wrong_password_rejected(app: &Application, f: &Fixture, credential_id: i64) {
    let path = format!("/erp/juridico/cofre/{}/revelacao", credential_id);
    let wrong = app
        .post(&path)
        .acting_as(&f.admin_a)
        .json(json!({ "password": "errada" }))
        .await;
    assert_no_secret(&wrong.text());
    wrong
        .assert_unprocessable()
        .assert_json_path("errors.password.0", "Senha incorreta.");
    app.assert_database_missing("activity_log", json!({ "action": "court_credential.revealed" }))
        .await;
}

#[laravel::test]
async fn revealing_requires_the_current_password_and_is_logged_without_values(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let credential = credential(f.firm_a.id, None).await?;
    let path = format!("/erp/juridico/cofre/{}/revelacao", credential.id);

    assert_wrong_password_rejected(&app, &f, credential.id).await;

    app.post(&path)
        .acting_as(&f.admin_a)
        .json(json!({ "password": USER_PASSWORD }))
        .await
        .assert_ok()
        .assert_header("cache-control", "no-store")
        .assert_json_path("login", LOGIN)
        .assert_json_path("password", PASSWORD)
        .assert_json_path("notes", NOTES);

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("court_credential.revealed"))
        .first()
        .await?
        .expect("reveal logged");
    assert_eq!(log.user_id, Some(f.admin_a.id));
    assert_eq!(log.subject_id, Some(credential.id));
    assert_eq!(log.metadata, json!({ "legal_case_id": null }));

    app.post(&path)
        .acting_as(&f.collaborator)
        .json(json!({ "password": USER_PASSWORD }))
        .await
        .assert_forbidden();

    Ok(())
}

/// An outsider sees no sealed-case credentials and cannot reveal or attach one to the sealed case.
async fn assert_outsider_blind_to_sealed_case(app: &Application, f: &Fixture, credential_id: i64, sealed_id: i64) {
    app.get("/erp/juridico/cofre")
        .acting_as(&f.outsider)
        .await
        .assert_inertia()
        .has_count("credentials", 0)
        .has_count("cases", 0);
    app.post(format!("/erp/juridico/cofre/{}/revelacao", credential_id))
        .acting_as(&f.outsider)
        .json(json!({ "password": USER_PASSWORD }))
        .await
        .assert_not_found();
    app.post("/erp/juridico/cofre")
        .acting_as(&f.outsider)
        .from("/erp/juridico/cofre")
        .form([
            ("portal_name", "PJe".to_string()),
            ("portal_login", "x".to_string()),
            ("portal_password", "y".to_string()),
            ("legal_case_id", sealed_id.to_string()),
        ])
        .await
        .assert_redirect_back_with_errors(&["legal_case_id"]);
}

#[laravel::test]
async fn credentials_of_a_sealed_case_follow_its_allow_list(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso sigiloso",
    })
    .await?;
    sealed.seal(f.admin_a.id).await?;
    let credential = credential(f.firm_a.id, Some(sealed.id)).await?;

    assert_outsider_blind_to_sealed_case(&app, &f, credential.id, sealed.id).await;

    app.get(format!("/erp/juridico/cases/{}", sealed.id))
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .has_count("confidentiality.credentials", 1)
        .missing("confidentiality.credentials.0.login");
    app.post(format!("/erp/juridico/cofre/{}/revelacao", credential.id))
        .acting_as(&f.admin_a)
        .json(json!({ "password": USER_PASSWORD }))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn other_firms_credentials_are_not_found(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let credential = credential(f.firm_a.id, None).await?;

    app.post(format!("/erp/juridico/cofre/{}/revelacao", credential.id))
        .acting_as(&f.admin_b)
        .json(json!({ "password": USER_PASSWORD }))
        .await
        .assert_not_found();
    app.put(format!("/erp/juridico/cofre/{}", credential.id))
        .acting_as(&f.admin_b)
        .form([("portal_name", "x"), ("portal_login", "y")])
        .await
        .assert_not_found();
    app.delete(format!("/erp/juridico/cofre/{}", credential.id))
        .acting_as(&f.admin_b)
        .await
        .assert_not_found();
    app.get("/erp/juridico/cofre")
        .acting_as(&f.admin_b)
        .await
        .assert_inertia()
        .has_count("credentials", 0);

    Ok(())
}

#[laravel::test]
async fn updating_keeps_login_password_and_notes_when_left_blank(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let credential = credential(f.firm_a.id, None).await?;

    // The page never receives login or notes, so a blank field keeps the stored value...
    app.put(format!("/erp/juridico/cofre/{}", credential.id))
        .acting_as(&f.admin_a)
        .form([("portal_name", "e-SAJ"), ("court_ref", "8.26")])
        .await
        .assert_redirect();

    let updated = CourtCredential::find_or_fail(credential.id).await?;
    assert_eq!(updated.portal_name, "e-SAJ");
    assert_eq!(text(&updated.login), LOGIN);
    assert_eq!(text(&updated.password), PASSWORD);
    assert_eq!(plain(&updated.notes).map(String::as_str), Some(NOTES));
    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("court_credential.updated"))
        .first()
        .await?
        .expect("logged");
    assert_eq!(log.metadata, json!({ "fields": ["portal_name"] }));

    app.put(format!("/erp/juridico/cofre/{}", credential.id))
        .acting_as(&f.admin_a)
        .form([
            ("portal_name", "e-SAJ"),
            ("portal_login", "novo.login"),
            ("portal_clear_notes", "1"),
        ])
        .await
        .assert_redirect();
    let updated = CourtCredential::find_or_fail(credential.id).await?;
    assert_eq!(text(&updated.login), "novo.login");
    assert!(updated.notes.is_none());

    Ok(())
}

#[laravel::test]
async fn a_password_is_required_when_creating(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

    app.post("/erp/juridico/cofre")
        .acting_as(&f.admin_a)
        .from("/erp/juridico/cofre")
        .form([("portal_name", "PJe"), ("portal_login", LOGIN), ("portal_notes", NOTES)])
        .await
        .assert_redirect_back_with_errors(&["portal_password"])
        .assert_session_missing_input("portal_password")
        .assert_session_missing_input("portal_login")
        .assert_session_missing_input("portal_notes");

    Ok(())
}

#[laravel::test]
async fn the_vault_link_is_only_offered_to_profiles_that_may_open_it(app: Application) -> laravel::Result<()> {
    // Owner decision (2026-12-03): hide "Cofre" from profiles without `law.credentials.view`. The shared
    // `auth.permissions` prop drives the navigation; the route itself still answers 403.
    let f = fixture().await?;
    let has_vault = |keys: Vec<String>| keys.iter().any(|k| k == "law.credentials.view");

    app.get("/erp/juridico/agenda")
        .acting_as(&f.collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("auth.permissions", move |keys: Vec<String>| !has_vault(keys));
    app.get("/erp/juridico/cofre")
        .acting_as(&f.collaborator)
        .await
        .assert_forbidden();

    app.get("/erp/juridico/agenda")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .satisfies("auth.permissions", move |keys: Vec<String>| has_vault(keys));

    Ok(())
}

/// The words of the notice are no login (#519): somebody would type them into the portal of the court.
#[laravel::test]
async fn a_lost_password_is_named_and_never_handed_out(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let damaged = credential(f.firm_a.id, None).await?;
    credential(f.firm_a.id, None).await?;
    let kept = lose("court_credentials", "password", damaged.id).await?;
    lose("court_credentials", "notes", damaged.id).await?;

    let page = app.get("/erp/juridico/cofre").acting_as(&f.admin_a).await;
    page.assert_ok().assert_inertia().has_count("credentials", 2);
    let answer = app
        .post(format!("/erp/juridico/cofre/{}/revelacao", damaged.id))
        .acting_as(&f.admin_a)
        .json(json!({ "password": USER_PASSWORD }))
        .await;
    answer
        .assert_ok()
        .assert_json_path("login", LOGIN)
        .assert_json_path("password", json!(null))
        .assert_json_path("notes_unreadable", true);
    assert!(!answer.text().contains(PLACEHOLDER));

    app.put(format!("/erp/juridico/cofre/{}", damaged.id))
        .acting_as(&f.admin_a)
        .form([
            ("portal_name", "e-SAJ novo"),
            ("portal_login", ""),
            ("portal_password", ""),
        ])
        .await
        .assert_redirect();
    assert_eq!(stored("court_credentials", "password", damaged.id).await?, Some(kept));
    Ok(())
}
