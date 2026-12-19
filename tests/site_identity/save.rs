use app::models::{ActivityLog, Firm, FirmUser, Profile, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

use super::{HOST, SETTINGS, second_firm, settings};
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[laravel::test]
async fn stale_identity_save_cannot_reenable_assistant_after_another_admin_disables_it(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin_a, admin_b) = seed_second_admin().await?;

    let target = format!("{SETTINGS}/{}", firm.id);
    enable_assistant_through_settings(&app, &admin_a, &target).await;
    let assistant_path = format!("{target}/website-assistant");
    let before_disable = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    let confirmation_date = before_disable.transfer_basis_confirmed_on.clone();
    let confirmer = before_disable.transfer_basis_confirmed_by;
    assert!(before_disable.website_assistant_enabled);

    app.post(&assistant_path)
        .acting_as(&admin_b)
        .form([("action", "disable")])
        .await
        .assert_redirect();

    // This is Admin A's still-open identity form. It contains no assistant opt-in controls.
    app.patch(&target)
        .acting_as(&admin_a)
        .json(settings())
        .await
        .assert_redirect();

    let after_stale_save = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    assert!(!after_stale_save.website_assistant_enabled);
    assert_eq!(after_stale_save.transfer_basis_confirmed_on, confirmation_date);
    assert_eq!(after_stale_save.transfer_basis_confirmed_by, confirmer);

    assert_assistant_audit_trail(&admin_a, &admin_b).await?;
    Ok(())
}

async fn enable_assistant_through_settings(app: &Application, admin_a: &User, target: &str) {
    app.patch(target)
        .acting_as(admin_a)
        .json(settings())
        .await
        .assert_redirect();
    let assistant_path = format!("{target}/website-assistant");
    app.post(&assistant_path)
        .acting_as(admin_a)
        .form([("action", "enable"), ("transfer_settings_revision", "1")])
        .await
        .assert_redirect();
}

async fn seed_second_admin() -> laravel::Result<(Firm, User, User)> {
    let firm = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    let admin_b = create!(User::factory() {
        email: "assistant-admin-b@example.test",
    })
    .await?;
    let administrator = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: admin_b.id,
        profile_id: administrator.id,
        active: true,
    })
    .await?;
    Ok((firm, admin_a, admin_b))
}

async fn assert_assistant_audit_trail(admin_a: &User, admin_b: &User) -> laravel::Result<()> {
    let enabled_events = ActivityLog::query()
        .filter(ActivityLog::action.eq("firm.website_assistant_enabled"))
        .get()
        .await?;
    let disabled_events = ActivityLog::query()
        .filter(ActivityLog::action.eq("firm.website_assistant_disabled"))
        .get()
        .await?;
    assert_eq!(enabled_events.len(), 1);
    assert_eq!(disabled_events.len(), 1);
    assert_eq!(enabled_events[0].user_id, Some(admin_a.id));
    assert_eq!(disabled_events[0].user_id, Some(admin_b.id));
    assert_eq!(
        disabled_events[0].metadata,
        json!({ "kind": "website_assistant_disabled" })
    );
    Ok(())
}

#[laravel::test]
async fn only_current_firm_administrators_can_view_and_save_identity(app: Application) -> laravel::Result<()> {
    let other = second_firm().await?;
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .unwrap();
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let target = format!("{SETTINGS}/{}", firm.id);

    assert_outsiders_are_refused(&app, &lawyer, &admin, &target, other.id).await;
    assert_admin_view_and_save(&app, &admin, &target).await;
    assert_public_identity_published(&app, &firm, &admin).await;
    assert_incomplete_identity_stays_closed(&app, &lawyer, &admin, &target).await;
    assert_complete_identity_enables_intake(&app, &firm, &admin, &target).await;
    Ok(())
}

async fn assert_outsiders_are_refused(app: &Application, lawyer: &User, admin: &User, target: &str, other_id: i64) {
    app.get(SETTINGS).await.assert_redirect();
    app.get(SETTINGS).acting_as(lawyer).await.assert_forbidden();
    app.patch(target)
        .acting_as(lawyer)
        .json(settings())
        .await
        .assert_forbidden();
    app.patch(format!("{SETTINGS}/{}", other_id))
        .acting_as(admin)
        .json(settings())
        .await
        .assert_status(404);
    app.get("/contato")
        .header("Host", HOST)
        .await
        .assert_inertia()
        .equals("publicIdentity", serde_json::Value::Null);
}

async fn assert_admin_view_and_save(app: &Application, admin: &User, target: &str) {
    app.get(SETTINGS)
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Adm/SiteIdentity")
        .equals("identity.website_assistant_enabled", false)
        .equals("identity.transfer_settings_revision", 0)
        .equals(
            "identity.transfer_destination_countries",
            app::models::firm::DEFAULT_WEBSITE_TRANSFER_DESTINATION,
        );
    app.patch(target)
        .acting_as(admin)
        .json(settings())
        .await
        .assert_redirect();
}

async fn assert_public_identity_published(app: &Application, firm: &Firm, admin: &User) {
    for path in [
        "/",
        "/contato",
        "/agendamento",
        "/atuacao/direito-tributario",
        "/privacidade",
    ] {
        app.get(path)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("publicIdentity.name", "Sociedade Exemplo")
            .equals("publicIdentity.registrations", json!(["OAB/SP 1234", "OAB/RJ 5678B"]));
    }
    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("assistantEnabled", false)
        .equals("controller.email", "privacidade@example.test")
        .equals("controller.phone", "+5511999876543");
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm.id, "user_id": admin.id, "action": "firm.site_identity_updated",
        }),
    )
    .await;
}

async fn assert_incomplete_identity_stays_closed(app: &Application, lawyer: &User, admin: &User, target: &str) {
    app.patch(target)
        .acting_as(admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234",
        }))
        .await
        .assert_redirect();
    app.get("/contato")
        .await
        .assert_inertia()
        .equals("publicIdentity", serde_json::Value::Null);
    app.get("/erp")
        .acting_as(admin)
        .await
        .assert_inertia()
        .equals("siteIdentity.missing", json!(["revocation_contact"]));
    app.get("/erp")
        .acting_as(lawyer)
        .await
        .assert_inertia()
        .equals("siteIdentity", serde_json::Value::Null);
}

async fn assert_complete_identity_enables_intake(app: &Application, firm: &Firm, admin: &User, target: &str) {
    app.patch(target)
        .acting_as(admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234",
            "revocation_phone": "+55 (11) 99987-6543",
        }))
        .await
        .assert_redirect();
    app.get("/contato")
        .await
        .assert_inertia()
        .equals("publicIdentity.name", "Sociedade Exemplo");
    app.post("/contato")
        .from("/contato")
        .form([
            ("first_name", "Joana"),
            ("last_name", "Silva"),
            ("phone", "11912345678"),
            ("email", "joana@example.test"),
            ("privacy_acknowledged", "1"),
        ])
        .await
        .assert_redirect_back_without_errors();
    app.assert_database_has(
        "contacts",
        json!({
            "firm_id": firm.id, "source": "website_form", "email": "joana@example.test",
        }),
    )
    .await;
}

#[laravel::test]
async fn invalid_oab_sections_and_revocation_contacts_are_rejected(app: Application) -> laravel::Result<()> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .unwrap();
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let target = format!("{SETTINGS}/{}", firm.id);

    for (field, value) in [
        ("registrations", "XX 1234"),
        ("registrations", "SP 0000"),
        ("revocation_email", "sem-arroba"),
        ("revocation_email", "lgpd#equipe@example.test"),
        ("revocation_email", "lgpd?equipe@example.test"),
        ("revocation_email", "lgpd%equipe@example.test"),
        ("revocation_email", "lgpd..equipe@example.test"),
        ("revocation_phone", "+55 (11) 0000-0000"),
        ("revocation_phone", "+55 (20) 99987-6543"),
        ("revocation_phone", "+1 415 555 0123"),
        ("revocation_phone", "(11) 89987-6543"),
    ] {
        let mut payload = settings();
        payload[field] = json!(value);
        app.patch(&target)
            .acting_as(&admin)
            .json(payload)
            .await
            .assert_status(422)
            .assert_invalid(&[field]);
    }
    Ok(())
}

#[laravel::test]
async fn settings_cannot_remove_the_last_revocation_channel_for_existing_consents(
    app: Application,
) -> laravel::Result<()> {
    let mut firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let target = format!("{SETTINGS}/{}", firm.id);
    submit_consent_contact(&app, &firm).await;

    let no_contact = json!({ "responsible_name": "Sociedade Exemplo", "registrations": "SP 1234" });
    assert_channel_removal_uses_institutional_email(&app, &admin, &target, &no_contact).await;

    update!(firm {
        slug: "another-firm",
        domain: Some(HOST.to_owned())
    })
    .await?;
    assert_revocation_email_is_required(&app, &admin, &target, &no_contact).await;

    update!(firm {
        phone: Some("(11) 3234-5678".to_owned())
    })
    .await?;
    assert_phone_channel_satisfies_requirement(&app, &admin, &target, no_contact).await;
    Ok(())
}

async fn submit_consent_contact(app: &Application, firm: &Firm) {
    app.post("/contato")
        .from("/contato")
        .json(json!({
            "first_name": "Joana", "last_name": "Silva", "email": "joana@example.test",
            "phone": "11912345678", "privacy_acknowledged": true, "newsletter": true,
            "consent_text_version": "2026-12-04.v1",
        }))
        .await
        .assert_redirect_back_without_errors();
    app.assert_database_has("contact_consents", json!({ "firm_id": firm.id }))
        .await;
}

async fn assert_channel_removal_uses_institutional_email(
    app: &Application,
    admin: &User,
    target: &str,
    no_contact: &serde_json::Value,
) {
    app.patch(target)
        .acting_as(admin)
        .json(no_contact.clone())
        .await
        .assert_redirect_to(SETTINGS);
    app.get("/privacidade")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.uses_institutional_email", true);
    app.patch(target)
        .acting_as(admin)
        .json(settings())
        .await
        .assert_redirect_to(SETTINGS);
}

async fn assert_revocation_email_is_required(
    app: &Application,
    admin: &User,
    target: &str,
    no_contact: &serde_json::Value,
) {
    app.patch(target)
        .acting_as(admin)
        .json(no_contact.clone())
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "revocation_email",
            "Mantenha um e-mail ou telefone para pedidos de revogação de consentimento.",
        )]);
    app.get("/privacidade")
        .header("Host", HOST)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.email", "privacidade@example.test");
}

async fn assert_phone_channel_satisfies_requirement(
    app: &Application,
    admin: &User,
    target: &str,
    no_contact: serde_json::Value,
) {
    app.patch(target)
        .acting_as(admin)
        .json(no_contact)
        .await
        .assert_redirect_to(SETTINGS);
    app.get("/privacidade")
        .header("Host", HOST)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("controller.phone", "+551132345678")
        .equals("publicIdentity", serde_json::Value::Null);
}

#[laravel::test]
async fn identity_settings_reject_unknown_keys(app: Application) -> laravel::Result<()> {
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let firm = seeded_firm().await?;
    let mut payload = settings();
    payload["published"] = json!(true);
    app.patch(format!("{SETTINGS}/{}", firm.id))
        .acting_as(&admin)
        .json(payload)
        .await
        .assert_status(422);
    app.get(SETTINGS)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.responsible_name", "Escritório de Demonstração");
    Ok(())
}
