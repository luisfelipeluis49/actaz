//! Erasure: removing a member with pseudonymization, data subjects' erasure requests, and lifting the secrecy of a
//! sealed case (#105, #81 round 2 F5 item 7, F6 and I11; ADR 0019).
//!
//! Lei 13.709/2018 (LGPD) Art. 13 §4º: "a pseudonimização é o tratamento por meio do qual um dado perde a
//! possibilidade de associação, direta ou indireta, a um indivíduo, senão pelo uso de informação adicional mantida
//! separadamente pelo controlador em ambiente controlado e seguro." Art. 7º VI: processing "para o exercício regular
//! de direitos em processo judicial, administrativo ou arbitral". Art. 18 VI: "eliminação dos dados pessoais tratados
//! com o consentimento do titular, exceto nas hipóteses previstas no art. 16 desta Lei".

use app::models::court_credential::CourtCredential;
use app::models::legal_case::CaseText;
use app::models::{
    ActivityLog, CaseMember, Firm, FirmUser, LegalCase, MemberOabRegistration, Profile, Publication, SealedCaseView,
    User, record_activity,
};
use app::seeders;
use app::services::member_removal::PSEUDONYM_PREFIX;
use app::services::retention;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};
use serde_json::json;

const TITLE: &str = "Inventário da família Andrade";
const DECISION: &str = "Decisão de fls. 212 que revogou o segredo de justiça";

struct Fixture {
    firm_a: Firm,
    admin_a: User,
    /// Autonomous lawyer: `law.cases.manage`, not `law.cases.sealed.manage`, not on the allow-list.
    outsider: User,
    /// Supervised lawyer, the member removed in the removal tests.
    member: User,
    member_membership: FirmUser,
    admin_b: User,
    sealed: LegalCase,
}

async fn fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = user_by_email("admin@gammarogoncalves.com.br").await?;
    let outsider = user_by_email("autonomo@gammarogoncalves.com.br").await?;
    let member = user_by_email("supervisionado@gammarogoncalves.com.br").await?;
    let member_membership = FirmUser::active_in_firm(member.id, firm_a.id)
        .await?
        .expect("membership");

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_b = create!(User::factory() { email: "admin-b@outro.com.br" }).await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;

    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: TITLE,
    })
    .await?;
    sealed.seal(admin_a.id).await?;

    Ok(Fixture {
        firm_a,
        admin_a,
        outsider,
        member,
        member_membership,
        admin_b,
        sealed,
    })
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn profile(name: &str) -> laravel::Result<Profile> {
    Ok(Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .expect("seeded profile"))
}

async fn credential(firm_id: i64, holder: Option<i64>, portal: &str) -> laravel::Result<CourtCredential> {
    create!(CourtCredential {
        firm_id: firm_id,
        portal_name: portal,
        login: "login-secreto".to_string(),
        password: "senha-secreta".to_string(),
        holder_user_id: holder,
    })
    .await
}

fn years_ago(years: i64) -> civil::Date {
    retention::today()
        .expect("today")
        .checked_sub(years.years())
        .expect("date")
}

async fn logs(action: &str) -> laravel::Result<Vec<ActivityLog>> {
    ActivityLog::query()
        .filter(ActivityLog::action.eq(action))
        .order_by(ActivityLog::id.asc())
        .get()
        .await
}

// --- Removing a member -------------------------------------------------------------------------------------------

#[laravel::test]
async fn removing_a_member_soft_deletes_and_pseudonymizes_them(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let real_name = f.member.name.clone();
    let real_email = f.member.email.clone();

    // Their traces: views of a sealed case, a login entry with their e-mail, an allow-list entry, an OAB
    // registration, a personal court login, and a firm login they created.
    CaseMember::add(f.firm_a.id, f.sealed.id, f.member.id, Some(f.admin_a.id)).await?;
    SealedCaseView::record(f.member.id, &f.sealed, "dossier").await?;
    SealedCaseView::record(f.admin_a.id, &f.sealed, "dossier").await?;
    let login = record_activity(
        Some(f.firm_a.id),
        Some(f.member.id),
        "auth.login",
        Some("User"),
        Some(f.member.id),
        json!({ "email": real_email }),
    )
    .await?;
    let oab = create!(MemberOabRegistration::factory() {
        firm_id: f.firm_a.id,
        user_id: f.member.id,
    })
    .await?;
    let personal = credential(f.firm_a.id, Some(f.member.id), "PJe pessoal").await?;
    let firm_login = credential(f.firm_a.id, None, "e-SAJ do escritório").await?;
    let other_holder = credential(f.firm_a.id, Some(f.outsider.id), "PJe de outro membro").await?;

    app.delete(format!("/adm/users/{}", f.member_membership.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();

    // Soft delete: the membership and the user row stay.
    let membership = FirmUser::find_or_fail(f.member_membership.id).await?;
    assert!(!membership.active);
    assert!(membership.removed_at.is_some());
    let user = User::find_or_fail(f.member.id).await?;
    assert!(user.deleted_at.is_some());
    assert!(user.name.starts_with(PSEUDONYM_PREFIX));
    assert_eq!(user.email, format!("{}@removido.invalid", user.name));
    assert!(user.remember_token.is_none());

    // The view log keeps the row under the same pseudonym; other viewers are untouched.
    let views = SealedCaseView::query()
        .filter(SealedCaseView::legal_case_id.eq(f.sealed.id))
        .order_by(SealedCaseView::id.asc())
        .get()
        .await?;
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].user_id, None);
    assert_eq!(views[0].user_pseudonym.as_deref(), Some(user.name.as_str()));
    assert_eq!(views[1].user_id, Some(f.admin_a.id));

    // The activity log keeps the entry, with the pseudonym instead of the e-mail.
    let login = ActivityLog::find_or_fail(login.id).await?;
    assert_eq!(login.user_id, Some(f.member.id));
    assert_eq!(login.metadata["email"], json!(user.email));

    // The personal login is gone; the firm's logins stay. The OAB pair is no longer searched.
    assert!(CourtCredential::find(personal.id).await?.is_none());
    assert!(CourtCredential::find(firm_login.id).await?.is_some());
    assert!(CourtCredential::find(other_holder.id).await?.is_some());
    assert!(!MemberOabRegistration::find_or_fail(oab.id).await?.active);
    assert!(!CaseMember::is_member(f.sealed.id, f.member.id).await?);

    // The removal is logged with counts only.
    let removal = logs("firm_user.removed").await?;
    assert_eq!(removal.len(), 1);
    assert_eq!(removal[0].subject_id, Some(f.member.id));
    assert_eq!(removal[0].metadata["credentials_deleted"], json!(1));
    assert_eq!(removal[0].metadata["views_pseudonymized"], json!(1));
    let everything = serde_json::to_string(&ActivityLog::query().get().await?).expect("json");
    assert!(!everything.contains(&real_email));
    assert!(!everything.contains(&real_name));

    // The panel shows the pseudonym (newest first: this visit, the admin's earlier view, then theirs), and the
    // person can no longer sign in.
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("confidentiality.views.2.user_name", json!(user.name));
    assert!(!User::query().filter(User::email.eq(&real_email)).exists().await?);

    // The admin page lists the member as removed, without any action.
    app.get("/adm/users")
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("members.2.user_id", f.member.id)
        .equals("members.2.removed", true)
        .equals("members.2.name", json!(user.name));

    Ok(())
}

#[laravel::test]
async fn a_member_of_another_firm_keeps_their_user_row(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    // The same person also works for firm B (an active membership there, listed first by id is firm A's).
    let firm_b = Firm::query()
        .filter(Firm::slug.eq("outro-escritorio"))
        .first()
        .await?
        .expect("firm b");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: f.member.id,
        profile_id: profile("Collaborator").await?.id,
        active: true,
    })
    .await?;
    SealedCaseView::record(f.member.id, &f.sealed, "dossier").await?;

    app.delete(format!("/adm/users/{}", f.member_membership.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();

    // Firm A's log no longer names them, but the person still exists for firm B.
    let user = User::find_or_fail(f.member.id).await?;
    assert_eq!(user.name, f.member.name);
    assert!(user.deleted_at.is_none());
    let view = SealedCaseView::query()
        .filter(SealedCaseView::legal_case_id.eq(f.sealed.id))
        .first()
        .await?
        .expect("view");
    assert_eq!(view.user_id, None);
    assert!(view.user_pseudonym.is_some_and(|p| p.starts_with(PSEUDONYM_PREFIX)));
    assert!(!FirmUser::find_or_fail(f.member_membership.id).await?.active);

    Ok(())
}

async fn keeps_user_row_for_other_firm_membership(app: &Application, status: &str) -> laravel::Result<()> {
    let f = fixture(app).await?;
    let firm_b = Firm::query()
        .filter(Firm::slug.eq("outro-escritorio"))
        .first()
        .await?
        .expect("firm b");
    // A membership that is not active (suspended or still invited) is still a membership.
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: f.member.id,
        profile_id: profile("Collaborator").await?.id,
        active: false,
        status: status.to_string(),
    })
    .await?;

    app.delete(format!("/adm/users/{}", f.member_membership.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();

    let user = User::find_or_fail(f.member.id).await?;
    assert_eq!(user.name, f.member.name, "status {status}");
    assert!(user.deleted_at.is_none(), "status {status}");
    Ok(())
}

#[laravel::test]
async fn a_suspended_membership_elsewhere_keeps_the_user_row(app: Application) -> laravel::Result<()> {
    keeps_user_row_for_other_firm_membership(&app, "suspenso").await
}

#[laravel::test]
async fn an_invited_membership_elsewhere_keeps_the_user_row(app: Application) -> laravel::Result<()> {
    keeps_user_row_for_other_firm_membership(&app, "convidado").await
}

#[laravel::test]
async fn removal_is_firm_scoped_and_guarded(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let admin_membership = FirmUser::active_in_firm(f.admin_a.id, f.firm_a.id)
        .await?
        .expect("admin membership");

    // Another firm's administrator gets 404; a member without `adm.users.manage` gets 403.
    app.delete(format!("/adm/users/{}", f.member_membership.id))
        .acting_as(&f.admin_b)
        .await
        .assert_not_found();
    app.delete(format!("/adm/users/{}", f.member_membership.id))
        .acting_as(&f.outsider)
        .await
        .assert_forbidden();
    // Nobody removes themselves, and the last user manager stays.
    app.delete(format!("/adm/users/{}", admin_membership.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();
    assert!(FirmUser::find_or_fail(admin_membership.id).await?.active);

    let second_admin = create!(User::factory() { email: "socio2@gammarogoncalves.com.br" }).await?;
    let second_membership = create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: second_admin.id,
        profile_id: profile("Administrator").await?.id,
        active: true,
    })
    .await?;
    // With two administrators, one may remove the other, but not then the last one.
    app.delete(format!("/adm/users/{}", second_membership.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();
    assert!(!FirmUser::find_or_fail(second_membership.id).await?.active);
    assert!(FirmUser::find_or_fail(f.member_membership.id).await?.active);
    assert!(logs("firm_user.removed").await?.len() == 1);

    Ok(())
}

// --- Erasure requests --------------------------------------------------------------------------------------------

fn erasure_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/pedidos-eliminacao")
}

#[laravel::test]
async fn an_erasure_request_is_refused_and_logged_while_the_period_runs(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let open = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;
    let closed_on = years_ago(2);
    let archived = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        status: "archived",
        closed_on: Some(closed_on),
    })
    .await?;

    for legal_case in [&open, &archived, &f.sealed] {
        app.post(erasure_path(legal_case.id))
            .acting_as(&f.admin_a)
            .form([("received_on", "2026-12-01")])
            .await
            .assert_redirect();
    }

    let refusals = logs("lgpd.erasure_refused").await?;
    assert_eq!(refusals.len(), 3);
    assert_eq!(refusals[0].subject_id, Some(open.id));
    assert_eq!(refusals[0].metadata["reason"], json!("retention_not_started"));
    assert_eq!(refusals[0].metadata["received_on"], json!("2026-12-01"));
    assert_eq!(refusals[1].metadata["reason"], json!("retention_period_running"));
    assert_eq!(
        refusals[1].metadata["retained_until"],
        json!(retention::retention_ends_on(closed_on).to_string())
    );
    assert!(
        refusals[1].metadata["legal_basis"]
            .as_str()
            .is_some_and(|b| b.contains("art. 7º VI"))
    );
    // A sealed case's refusal holds no case text.
    assert!(
        !serde_json::to_string(&refusals[2].metadata)
            .expect("json")
            .contains(TITLE)
    );

    Ok(())
}

#[laravel::test]
async fn an_erasure_request_after_the_period_purges_the_case_now(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let archived = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        status: "closed",
        closed_on: Some(years_ago(6)),
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: Some(archived.id),
        status: "matched",
    })
    .await?;

    app.post(erasure_path(archived.id))
        .acting_as(&f.admin_a)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_redirect();

    assert!(
        Publication::find_or_fail(publication.id)
            .await?
            .content_purged_at
            .is_some()
    );
    let fulfilled = logs("lgpd.erasure_fulfilled").await?;
    assert_eq!(fulfilled.len(), 1);
    assert_eq!(fulfilled[0].metadata["publications_scrubbed"], json!(1));

    Ok(())
}

#[laravel::test]
async fn erasure_requests_need_the_permission_and_a_visible_case(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let open = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;

    // Without `law.erasure_requests.manage`.
    app.post(erasure_path(open.id))
        .acting_as(&f.outsider)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_forbidden();
    // Another firm's case, and a sealed case the user can't see: 404.
    app.post(erasure_path(open.id))
        .acting_as(&f.admin_b)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_not_found();
    app.post(erasure_path(f.sealed.id))
        .acting_as(&f.outsider)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_not_found();
    // The date is required.
    app.post(erasure_path(open.id))
        .acting_as(&f.admin_a)
        .form([("received_on", "")])
        .await
        .assert_invalid(&["received_on"]);
    assert!(logs("lgpd.erasure_refused").await?.is_empty());

    Ok(())
}

// --- Lifting the secrecy (F6) ------------------------------------------------------------------------------------

fn lift_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/levantamento-sigilo")
}

fn release_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/liberacao")
}

#[laravel::test]
async fn lifting_records_the_decision_and_release_needs_a_confirmation(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let case_url = format!("/erp/juridico/cases/{}", f.sealed.id);

    // Releasing before the lifting is recorded is refused.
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
    assert_eq!(
        case.secrecy_lift_decision.as_deref().map(String::as_str),
        Some(DECISION)
    );
    let case_id = case.id;
    let raw: Option<String> = db::query!("SELECT secrecy_lift_decision FROM legal_cases WHERE id = {case_id}")
        .scalar()
        .await?;
    assert!(!raw.expect("stored").contains("fls. 212"), "stored encrypted");
    app.get(&case_url).acting_as(&f.outsider).await.assert_not_found();
    let lifted = logs("legal_case.secrecy_lifted").await?;
    assert_eq!(lifted[0].metadata, json!({ "lifted_on": "2026-11-30" }));
    app.get(&case_url)
        .acting_as(&f.admin_a)
        .await
        .assert_inertia()
        .equals("confidentiality.secrecy_lifted_on", "2026-11-30")
        .equals("confidentiality.can_lift_secrecy", true);

    // Without the confirmation, nothing changes.
    app.post(release_path(f.sealed.id))
        .acting_as(&f.admin_a)
        .form([("confirm", "")])
        .await
        .assert_invalid(&["confirm"]);
    assert!(LegalCase::find_or_fail(f.sealed.id).await?.is_sealed);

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
    app.get(&case_url).acting_as(&f.outsider).await.assert_ok();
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
    let f = fixture(&app).await?;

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
    // Date and decision are required, and the date can't be in the future.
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
    let f = fixture(&app).await?;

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

#[laravel::test]
async fn a_credential_holder_must_be_an_active_member_of_the_firm(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;

    app.post("/erp/juridico/cofre")
        .acting_as(&f.admin_a)
        .form([
            ("portal_name", "PJe".to_string()),
            ("portal_login", "login".to_string()),
            ("portal_password", "senha".to_string()),
            ("holder_user_id", f.admin_b.id.to_string()),
        ])
        .await
        .assert_invalid(&["holder_user_id"]);
    app.post("/erp/juridico/cofre")
        .acting_as(&f.admin_a)
        .form([
            ("portal_name", "PJe".to_string()),
            ("portal_login", "login".to_string()),
            ("portal_password", "senha".to_string()),
            ("holder_user_id", f.member.id.to_string()),
        ])
        .await
        .assert_redirect();
    let stored = CourtCredential::query()
        .filter(CourtCredential::firm_id.eq(f.firm_a.id))
        .first()
        .await?
        .expect("credential");
    assert_eq!(stored.holder_user_id, Some(f.member.id));

    Ok(())
}
