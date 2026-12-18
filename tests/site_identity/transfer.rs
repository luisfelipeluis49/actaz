use app::models::{Firm, FirmUser, Profile, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::gemini_transport;

use super::{HOST, SETTINGS, app_with_gemini, second_firm, settings};
use crate::common::members::{ADMIN_EMAIL, seeded_firm, seeded_user};

#[laravel::test(app = app_with_gemini)]
async fn website_assistant_transfer_confirmation_is_firm_scoped_and_audited(app: Application) -> laravel::Result<()> {
    let mut firm_a = seeded_firm().await?;
    let mut firm_b = second_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let target = format!("{SETTINGS}/{}", firm_a.id);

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

    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin)
        .json(json!({ "action": "enable" }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente.",
        )]);

    app.patch(&target)
        .acting_as(&admin)
        .form([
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
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.transfer_settings_revision", 1);
    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin)
        .form([("action", "enable"), ("transfer_settings_revision", "1")])
        .await
        .assert_redirect();

    let enabled = Firm::find_or_fail(firm_a.id).await?.public_site_identity.unwrap();
    assert!(enabled.website_assistant_is_enabled());
    assert!(enabled.transfer_basis_confirmed_on.is_some());
    assert_eq!(enabled.transfer_basis_confirmed_by, Some(admin.id));
    let confirmed_on = enabled.transfer_basis_confirmed_on.clone();
    let mut changed_transfer = settings();
    changed_transfer["transfer_destination_countries"] = json!("Canadá");
    app.patch(&target)
        .acting_as(&admin)
        .json(changed_transfer)
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Desative o assistente antes de alterar os dados de transferência internacional.",
        )]);
    let after_rejected_edit = Firm::find_or_fail(firm_a.id).await?.public_site_identity.unwrap();
    assert!(after_rejected_edit.website_assistant_enabled);
    assert_eq!(after_rejected_edit.transfer_basis_confirmed_on, confirmed_on);
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "user_id": admin.id,
            "action": "firm.website_assistant_enabled",
            "subject_type": "Firm",
            "subject_id": firm_a.id,
            "metadata": { "kind": "website_assistant_enabled" },
        }),
    )
    .await;

    let transport = gemini_transport::FakeGeminiTransport::install(
        &app,
        [gemini_transport::response(
            200,
            gemini_transport::interaction_reply("firm-a-chat", "gemini-3.5-flash-lite", "Olá!"),
        )],
    );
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
    assert_eq!(transport.requests().len(), 1);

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

    let mut identity = Firm::find_or_fail(firm_a.id).await?.public_site_identity.unwrap();
    identity.revocation_email = None;
    identity.revocation_phone = None;
    update!(firm_a {
        public_site_identity: Some(identity)
    })
    .await?;
    app.get("/privacidade")
        .await
        .assert_inertia()
        .equals("assistantEnabled", false);
    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_forbidden();
    assert_eq!(transport.requests().len(), 1);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn stale_transfer_revision_rejects_assistant_enable_without_recording_or_sending(
    app: Application,
) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    let admin_b = create!(User::factory() {
        email: "stale-transfer-admin-b@example.test",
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

    let target = format!("{SETTINGS}/{}", firm.id);
    app.patch(&target)
        .acting_as(&admin_a)
        .json(settings())
        .await
        .assert_redirect();

    // Admin A loads the settings page and sees revision 1.
    app.get(SETTINGS)
        .acting_as(&admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("identity.transfer_settings_revision", 1);

    // Admin B changes the destination countries before Admin A confirms, bumping revision to 2.
    let mut updated = settings();
    updated["transfer_destination_countries"] = json!("Estados Unidos e União Europeia");
    app.patch(&target)
        .acting_as(&admin_b)
        .json(updated)
        .await
        .assert_redirect();

    let transport = gemini_transport::FakeGeminiTransport::install(&app, []);

    // Admin A submits the stale enable with revision 1.
    app.post(format!("{target}/website-assistant"))
        .acting_as(&admin_a)
        .json(json!({ "action": "enable", "transfer_settings_revision": 1 }))
        .await
        .assert_status(422)
        .assert_invalid_messages(&[(
            "transfer_destination_countries",
            "Os dados de transferência internacional foram alterados por outro usuário. Recarregue a página e confirme novamente.",
        )]);

    let identity = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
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
            "firm_id": firm.id,
            "action": "firm.website_assistant_enabled",
        }),
    )
    .await;

    app.post("/chatbot/messages")
        .json(json!({ "message": "Olá" }))
        .await
        .assert_status(503);
    assert!(transport.requests().is_empty());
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
        .json(settings())
        .await
        .assert_redirect();

    // Omitting transfer_destination_countries preserves the saved value.
    app.patch(&target)
        .acting_as(&admin)
        .json(json!({
            "responsible_name": "Sociedade Exemplo",
            "registrations": "SP 1234",
            "revocation_email": "privacidade@example.test",
        }))
        .await
        .assert_redirect();
    assert_eq!(
        Firm::find_or_fail(firm.id)
            .await?
            .public_site_identity
            .unwrap()
            .transfer_destination_countries
            .as_deref(),
        Some("Estados Unidos e demais países onde o Google mantém infraestrutura")
    );

    // Explicitly clearing transfer_destination_countries clears it and stops /privacidade disclosure.
    app.patch(&target)
        .acting_as(&admin)
        .form([
            ("responsible_name", "Sociedade Exemplo"),
            ("registrations", "SP 1234"),
            ("revocation_email", "privacidade@example.test"),
            ("transfer_mechanism", "anpd_standard_contractual_clauses"),
            ("transfer_destination_countries", ""),
        ])
        .await
        .assert_redirect();

    let cleared = Firm::find_or_fail(firm.id).await?.public_site_identity.unwrap();
    assert!(cleared.transfer_destination_countries.is_none());
    assert_eq!(cleared.transfer_settings_revision, 2);

    app.get("/privacidade")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("assistantEnabled", false)
        .equals("assistantTransfer.destination_countries", serde_json::Value::Null);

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
        .json(settings())
        .await
        .assert_redirect();
    update!(other {
        public_site_identity: Firm::find_or_fail(firm.id).await?.public_site_identity,
    })
    .await?;

    let payload = [("action", "enable"), ("transfer_settings_revision", "1")];
    app.post(format!("{target}/website-assistant"))
        .form(payload)
        .await
        .assert_redirect();
    app.post(format!("{target}/website-assistant"))
        .acting_as(&lawyer)
        .form(payload)
        .await
        .assert_forbidden();
    app.post(format!("{SETTINGS}/{}/website-assistant", other.id))
        .acting_as(&admin)
        .form(payload)
        .await
        .assert_status(404);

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
