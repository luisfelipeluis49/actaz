use app::models::{Firm, FirmUser, Profile, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::gemini_transport;
use crate::common::site_identity::current_form;

use super::{HOST, SETTINGS, app_with_gemini, second_firm, settings};
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[laravel::test(app = app_with_gemini)]
async fn website_assistant_transfer_confirmation_is_firm_scoped_and_audited(app: Application) -> laravel::Result<()> {
    let mut firm_a = seeded_firm().await?;
    let firm_b = second_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let target = format!("{SETTINGS}/{}", firm_a.id);
    seed_second_firm_identity(firm_b).await?;

    assert_enable_needs_destination_countries(&app, &admin, &target).await;
    save_transfer_settings_and_enable(&app, &admin, &target).await;
    assert_transfer_edit_blocked_while_enabled(&app, &admin, &target, firm_a.id).await?;
    assert_enable_is_audited(&app, &admin, firm_a.id).await;

    let transport = gemini_transport::FakeGeminiTransport::install(
        &app,
        [gemini_transport::response(
            200,
            gemini_transport::interaction_reply("firm-a-chat", "gemini-3.5-flash-lite", "Olá!"),
        )],
    );
    assert_chatbot_is_scoped_to_firm_host(&app).await;
    assert_eq!(transport.requests().len(), 1);

    assert_privacy_discloses_enabled_assistant(&app).await;
    let mut identity = Firm::find_or_fail(firm_a.id).await?.public_site_identity.unwrap();
    identity.revocation_email = None;
    identity.revocation_phone = None;
    update!(firm_a {
        public_site_identity: Some(identity)
    })
    .await?;
    assert_assistant_is_withdrawn(&app).await;
    assert_eq!(transport.requests().len(), 1);
    Ok(())
}

async fn assert_assistant_is_withdrawn(app: &Application) {
    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("assistantEnabled", false);
    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_forbidden();
}

async fn seed_second_firm_identity(mut firm_b: Firm) -> laravel::Result<()> {
    update!(firm_b {
        public_site_identity: Some(app::models::firm::PublicSiteIdentity {
            responsible_name: Some("Segundo Escritório".to_owned()),
            registrations: vec![app::models::firm::PublicOabRegistration {
                number: "12345".to_owned(),
                state: "SP".to_owned(),
            }],
            revocation_email: Some("privacidade@segundo.example.test".to_owned()),
            ..Default::default()
        })
    })
    .await?;
    Ok(())
}

async fn assert_enable_needs_destination_countries(app: &Application, admin: &User, target: &str) {
    app.post(format!("{target}/website-assistant"))
        .acting_as(admin)
        .json(json!({ "action": "enable" }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente.",
        )]);
}

async fn save_transfer_settings_and_enable(app: &Application, admin: &User, target: &str) {
    app.patch(target)
        .acting_as(admin)
        .form([
            ("revision", "0"),
            ("responsible_name", "Sociedade Exemplo"),
            ("registrations", "SP 1234"),
            ("revocation_email", "privacidade@example.test"),
            ("transfer_mechanism", "anpd_standard_contractual_clauses"),
            (
                "transfer_destination_countries",
                "Estados Unidos e demais países onde o Google mantém infraestrutura",
            ),
        ])
        .await
        .assert_redirect();
    app.get(SETTINGS)
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.transfer_settings_revision", 1);
    app.post(format!("{target}/website-assistant"))
        .acting_as(admin)
        .form([("action", "enable"), ("transfer_settings_revision", "1")])
        .await
        .assert_redirect();
}

async fn assert_transfer_edit_blocked_while_enabled(
    app: &Application,
    admin: &User,
    target: &str,
    firm_id: i64,
) -> laravel::Result<()> {
    let enabled = Firm::find_or_fail(firm_id).await?.public_site_identity.unwrap();
    assert!(enabled.website_assistant_is_enabled());
    assert!(enabled.transfer_basis_confirmed_on.is_some());
    assert_eq!(enabled.transfer_basis_confirmed_by, Some(admin.id));
    let confirmed_on = enabled.transfer_basis_confirmed_on.clone();
    let mut changed_transfer = settings();
    changed_transfer["transfer_destination_countries"] = json!("Canadá");
    app.patch(target)
        .acting_as(admin)
        .json(current_form(target, changed_transfer).await)
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Desative o assistente antes de alterar os dados de transferência internacional.",
        )]);
    let after_rejected_edit = Firm::find_or_fail(firm_id).await?.public_site_identity.unwrap();
    assert!(after_rejected_edit.website_assistant_enabled);
    assert_eq!(after_rejected_edit.transfer_basis_confirmed_on, confirmed_on);
    Ok(())
}

async fn assert_enable_is_audited(app: &Application, admin: &User, firm_id: i64) {
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_id,
            "user_id": admin.id,
            "action": "firm.website_assistant_enabled",
            "subject_type": "Firm",
            "subject_id": firm_id,
            "metadata": { "kind": "website_assistant_enabled" },
        }),
    )
    .await;
}

async fn assert_chatbot_is_scoped_to_firm_host(app: &Application) {
    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_ok()
        .assert_json(json!({ "reply": "Olá!" }));
    app.post("/chatbot/messages")
        .header("Host", HOST)
        .json(json!({ "message": "Olá" }))
        .await
        .assert_status(503)
        .assert_json(json!({
            "unavailable": true,
            "reply": "O assistente não está configurado. Fale com a nossa equipe pelo botão \"Prefiro falar com a equipe\"."
        }));
}

async fn assert_privacy_discloses_enabled_assistant(app: &Application) {
    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("assistantEnabled", true)
        .equals(
            "assistantTransfer.destination_countries",
            "Estados Unidos e demais países onde o Google mantém infraestrutura",
        )
        .equals("assistantTransfer.mechanism", "anpd_standard_contractual_clauses");
    app.get("/privacidade")
        .header("Host", HOST)
        .await
        .assert_inertia()
        .equals("assistantEnabled", false);
}

#[laravel::test(app = app_with_gemini)]
async fn stale_transfer_revision_rejects_assistant_enable_without_recording_or_sending(
    app: Application,
) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    let admin_b = add_second_firm_admin(firm.id).await?;

    let target = format!("{SETTINGS}/{}", firm.id);
    app.patch(&target)
        .acting_as(&admin_a)
        .json(current_form(&target, settings()).await)
        .await
        .assert_redirect();

    // Admin A loads the settings page and sees revision 1.
    app.get(SETTINGS)
        .acting_as(&admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.transfer_settings_revision", 1);

    change_destination_as_other_admin(&app, &admin_b, &target).await;
    let transport = gemini_transport::FakeGeminiTransport::install(&app, []);
    attempt_stale_enable(&app, &admin_a, &target).await;
    assert_stale_enable_recorded_nothing(&app, firm.id).await?;

    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_status(503);
    assert!(transport.requests().is_empty());
    Ok(())
}

async fn add_second_firm_admin(firm_id: i64) -> laravel::Result<User> {
    let admin_b = create!(User::factory() {
        email: "stale-transfer-admin-b@example.test",
    })
    .await?;
    let administrator = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id,
        user_id: admin_b.id,
        profile_id: administrator.id,
        active: true,
    })
    .await?;
    Ok(admin_b)
}

async fn change_destination_as_other_admin(app: &Application, admin_b: &User, target: &str) {
    // Admin B changes the destination countries before Admin A confirms, bumping revision to 2.
    let mut updated = settings();
    updated["transfer_destination_countries"] = json!("Estados Unidos e União Europeia");
    app.patch(target)
        .acting_as(admin_b)
        .json(current_form(target, updated).await)
        .await
        .assert_redirect();
}

async fn attempt_stale_enable(app: &Application, admin_a: &User, target: &str) {
    // Admin A submits the stale enable with revision 1.
    app.post(format!("{target}/website-assistant"))
        .acting_as(admin_a)
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Os dados de transferência internacional foram alterados por outro usuário. Recarregue a página e confirme novamente.",
        )]);
}

async fn assert_stale_enable_recorded_nothing(app: &Application, firm_id: i64) -> laravel::Result<()> {
    let identity = Firm::find_or_fail(firm_id).await?.public_site_identity.unwrap();
    assert!(!identity.website_assistant_enabled);
    assert!(identity.transfer_basis_confirmed_on.is_none());
    assert!(identity.transfer_basis_confirmed_by.is_none());
    assert_eq!(identity.transfer_settings_revision, 2);
    assert_eq!(
        identity.transfer_destination_countries.as_deref(),
        Some("Estados Unidos e União Europeia")
    );
    app.assert_database_missing(
        "activity_log",
        json!({
            "firm_id": firm_id,
            "action": "firm.website_assistant_enabled",
        }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn clearing_transfer_destination_clears_privacy_disclosure_and_blocks_enable(
    app: Application,
) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let target = format!("{SETTINGS}/{}", firm.id);

    app.patch(&target)
        .acting_as(&admin)
        .json(current_form(&target, settings()).await)
        .await
        .assert_redirect();

    assert_omitted_destination_is_preserved(&app, &admin, &target, firm.id).await?;
    assert_clearing_destination_stops_disclosure(&app, &admin, &target, firm.id).await?;

    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin)
        .json(json!({ "action": "enable", "transfer_settings_revision": 2 }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente.",
        )]);
    Ok(())
}

async fn assert_omitted_destination_is_preserved(
    app: &Application,
    admin: &User,
    target: &str,
    firm_id: i64,
) -> laravel::Result<()> {
    // Omitting transfer_destination_countries preserves the saved value.
    app.patch(target)
        .acting_as(admin)
        .json(
            current_form(
                target,
                json!({
                    "responsible_name": "Sociedade Exemplo",
                    "registrations": "SP 1234",
                    "revocation_email": "privacidade@example.test",
                }),
            )
            .await,
        )
        .await
        .assert_redirect();
    assert_eq!(
        Firm::find_or_fail(firm_id)
            .await?
            .public_site_identity
            .unwrap()
            .transfer_destination_countries
            .as_deref(),
        Some("Estados Unidos e demais países onde o Google mantém infraestrutura")
    );
    Ok(())
}

async fn assert_clearing_destination_stops_disclosure(
    app: &Application,
    admin: &User,
    target: &str,
    firm_id: i64,
) -> laravel::Result<()> {
    // Explicitly clearing transfer_destination_countries clears it and stops /privacidade disclosure.
    app.patch(target)
        .acting_as(admin)
        .form([
            ("revision", "2"),
            ("responsible_name", "Sociedade Exemplo"),
            ("registrations", "SP 1234"),
            ("revocation_email", "privacidade@example.test"),
            ("transfer_mechanism", "anpd_standard_contractual_clauses"),
            ("transfer_destination_countries", ""),
        ])
        .await
        .assert_redirect();

    let cleared = Firm::find_or_fail(firm_id).await?.public_site_identity.unwrap();
    assert!(cleared.transfer_destination_countries.is_none());
    assert_eq!(cleared.transfer_settings_revision, 2);

    app.get("/privacidade")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("assistantEnabled", false)
        .equals("assistantTransfer.destination_countries", serde_json::Value::Null);
    Ok(())
}

#[laravel::test]
async fn only_current_firm_administrators_can_toggle_website_assistant(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let mut other = second_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;

    let target = format!("{SETTINGS}/{}", firm.id);
    app.patch(&target)
        .acting_as(&admin)
        .json(current_form(&target, settings()).await)
        .await
        .assert_redirect();
    update!(other {
        public_site_identity: Firm::find_or_fail(firm.id).await?.public_site_identity,
    })
    .await?;

    assert_toggle_refused_for_outsiders(&app, &lawyer, &admin, &target, other.id).await;
    for checked_firm_id in [firm.id, other.id] {
        let identity = Firm::find_or_fail(checked_firm_id).await?.public_site_identity.unwrap();
        assert!(!identity.website_assistant_enabled);
        assert!(identity.transfer_basis_confirmed_on.is_none());
        assert!(identity.transfer_basis_confirmed_by.is_none());
    }
    app.assert_database_missing("activity_log", json!({ "action": "firm.website_assistant_enabled" }))
        .await;
    app.assert_database_missing("activity_log", json!({ "action": "firm.website_assistant_disabled" }))
        .await;
    Ok(())
}

async fn assert_toggle_refused_for_outsiders(
    app: &Application,
    lawyer: &User,
    admin: &User,
    target: &str,
    other_id: i64,
) {
    let payload = [("action", "enable"), ("transfer_settings_revision", "1")];
    app.post(format!("{target}/website-assistant"))
        .form(payload)
        .await
        .assert_redirect();
    app.post(format!("{target}/website-assistant"))
        .acting_as(lawyer)
        .form(payload)
        .await
        .assert_forbidden();
    app.post(format!("{SETTINGS}/{}/website-assistant", other_id))
        .acting_as(admin)
        .form(payload)
        .await
        .assert_status(404);
}
