use super::{Fixture, credential, fixture, logs, seeded_profile};
use app::models::court_credential::CourtCredential;
use app::models::{
    ActivityLog, CaseMember, Firm, FirmUser, MemberOabRegistration, SealedCaseView, User, record_activity,
};
use app::services::member_removal::PSEUDONYM_PREFIX;
use app::support::pseudonym::readable_name;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// Ids of the traces a member leaves behind.
struct MemberTraces {
    login_id: i64,
    oab_id: i64,
    personal_id: i64,
    firm_login_id: i64,
    other_holder_id: i64,
}

/// Their traces: views of a sealed case, a login entry with their e-mail, an allow-list entry, an OAB
/// registration, a personal court login, and a firm login they created.
async fn seed_member_traces(f: &Fixture, real_email: &str) -> laravel::Result<MemberTraces> {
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
    Ok(MemberTraces {
        login_id: login.id,
        oab_id: oab.id,
        personal_id: personal.id,
        firm_login_id: firm_login.id,
        other_holder_id: other_holder.id,
    })
}

/// The e-mail of a removed user keeps the pseudonym; the name is the readable form of it.
fn pseudonym_of(user: &User) -> &str {
    user.email.strip_suffix("@removido.invalid").expect("a pseudonym")
}

/// Soft delete: the membership and the user row stay, and the user is pseudonymized and signed out.
async fn assert_member_soft_deleted(f: &Fixture) -> laravel::Result<User> {
    let membership = FirmUser::find_or_fail(f.member_membership.id).await?;
    assert!(!membership.active);
    assert!(membership.removed_at.is_some());
    let user = User::find_or_fail(f.member.id).await?;
    assert!(user.deleted_at.is_some());
    let pseudonym = pseudonym_of(&user);
    assert!(pseudonym.starts_with(PSEUDONYM_PREFIX));
    assert_eq!(user.name, readable_name(pseudonym));
    assert!(user.name.starts_with("Usuário removido ("));
    assert!(user.remember_token.is_none());
    Ok(user)
}

/// The view log keeps the row under the same pseudonym, and the activity log keeps the login entry.
async fn assert_views_and_login_pseudonymized(f: &Fixture, login_id: i64, user: &User) -> laravel::Result<()> {
    // Other viewers are untouched.
    let views = SealedCaseView::query()
        .filter(SealedCaseView::legal_case_id.eq(f.sealed.id))
        .order_by(SealedCaseView::id.asc())
        .get()
        .await?;
    assert_eq!(views.len(), 2);
    assert_eq!(views[0].user_id, None);
    assert_eq!(views[0].user_pseudonym.as_deref(), Some(pseudonym_of(user)));
    assert_eq!(views[1].user_id, Some(f.admin_a.id));

    // The activity log keeps the entry, with any legacy e-mail key stripped.
    let login = ActivityLog::find_or_fail(login_id).await?;
    assert_eq!(login.user_id, Some(f.member.id));
    assert!(login.metadata.get("email").is_none());
    Ok(())
}

/// The personal login is gone; the firm's logins stay. The OAB pair is no longer searched.
async fn assert_credentials_after_removal(f: &Fixture, traces: &MemberTraces) -> laravel::Result<()> {
    assert!(CourtCredential::find(traces.personal_id).await?.is_none());
    assert!(CourtCredential::find(traces.firm_login_id).await?.is_some());
    assert!(CourtCredential::find(traces.other_holder_id).await?.is_some());
    assert!(!MemberOabRegistration::find_or_fail(traces.oab_id).await?.active);
    assert!(!CaseMember::is_member(f.sealed.id, f.member.id).await?);
    Ok(())
}

/// The removal is logged with counts only, and neither the name nor the e-mail appears in the activity log.
async fn assert_removal_logged_without_identity(f: &Fixture, real_name: &str, real_email: &str) -> laravel::Result<()> {
    let removal = logs("firm_user.removed").await?;
    assert_eq!(removal.len(), 1);
    assert_eq!(removal[0].subject_id, Some(f.member.id));
    assert_eq!(removal[0].metadata["credentials_deleted"], json!(1));
    assert_eq!(removal[0].metadata["views_pseudonymized"], json!(1));
    let everything = serde_json::to_string(&ActivityLog::query().get().await?).expect("json");
    assert!(!everything.contains(real_email));
    assert!(!everything.contains(real_name));
    Ok(())
}

/// The panel shows the readable pseudonym, the person can no longer sign in, and the admin page lists them as removed.
async fn assert_panel_and_admin_page(
    app: &Application,
    f: &Fixture,
    user: &User,
    real_email: &str,
) -> laravel::Result<()> {
    // The panel shows the pseudonym (newest first: this visit, the admin's earlier view, then theirs), and the
    // person can no longer sign in.
    app.get(format!("/erp/juridico/cases/{}", f.sealed.id))
        .acting_as(&f.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("confidentiality.views.2.user_name", json!(user.name));
    assert!(!User::query().filter(User::email.eq(real_email)).exists().await?);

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
async fn removing_a_member_soft_deletes_and_pseudonymizes_them(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let real_name = f.member.name.clone();
    let real_email = f.member.email.clone();
    let traces = seed_member_traces(&f, &real_email).await?;

    app.delete(format!("/adm/users/{}", f.member_membership.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();

    let user = assert_member_soft_deleted(&f).await?;
    assert_views_and_login_pseudonymized(&f, traces.login_id, &user).await?;
    assert_credentials_after_removal(&f, &traces).await?;
    assert_removal_logged_without_identity(&f, &real_name, &real_email).await?;
    assert_panel_and_admin_page(&app, &f, &user, &real_email).await?;

    Ok(())
}

#[laravel::test]
async fn a_member_of_another_firm_keeps_their_user_row(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    // The same person also works for firm B (an active membership there, listed first by id is firm A's).
    let firm_b = Firm::query()
        .filter(Firm::slug.eq("outro-escritorio"))
        .first()
        .await?
        .expect("firm b");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: f.member.id,
        profile_id: seeded_profile("Collaborator").await?.id,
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
    let f = fixture().await?;
    let firm_b = Firm::query()
        .filter(Firm::slug.eq("outro-escritorio"))
        .first()
        .await?
        .expect("firm b");
    // A membership that is not active (suspended or still invited) is still a membership.
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: f.member.id,
        profile_id: seeded_profile("Collaborator").await?.id,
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

/// A second administrator of firm A, so that one administrator may be removed.
async fn seed_second_administrator(f: &Fixture) -> laravel::Result<FirmUser> {
    let second_admin = create!(User::factory() { email: "socio2@gammarogoncalves.com.br" }).await?;
    create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: second_admin.id,
        profile_id: seeded_profile("Administrator").await?.id,
        active: true,
    })
    .await
}

#[laravel::test]
async fn removal_is_firm_scoped_and_guarded(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

    let second_membership = seed_second_administrator(&f).await?;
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

#[laravel::test]
async fn a_credential_holder_must_be_an_active_member_of_the_firm(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;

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
