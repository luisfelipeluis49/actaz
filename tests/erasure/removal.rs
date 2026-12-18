use super::{credential, fixture, logs, seeded_profile};
use app::models::court_credential::CourtCredential;
use app::models::{
    ActivityLog, CaseMember, Firm, FirmUser, MemberOabRegistration, SealedCaseView, User, record_activity,
};
use app::services::member_removal::PSEUDONYM_PREFIX;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn removing_a_member_soft_deletes_and_pseudonymizes_them(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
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

    let second_admin = create!(User::factory() { email: "socio2@gammarogoncalves.com.br" }).await?;
    let second_membership = create!(FirmUser {
        firm_id: f.firm_a.id,
        user_id: second_admin.id,
        profile_id: seeded_profile("Administrator").await?.id,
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
