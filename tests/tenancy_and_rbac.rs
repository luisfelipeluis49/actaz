use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::seeders;
use app::services::agents::{AgentMessage, FakeLlmProvider, LlmProvider, ModelTier};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient};
use app::support::money::Money;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn seed_two_firms_and_users(app: &Application) -> laravel::Result<(Firm, Firm, User, User)> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;

    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");

    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b@outro.com.br",
    })
    .await?;

    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    Ok((firm_a, firm_b, admin_a, admin_b))
}

#[laravel::test]
async fn cross_tenant_reads_and_writes_are_blocked(app: Application) -> laravel::Result<()> {
    let (_firm_a, firm_b, admin_a, admin_b) = seed_two_firms_and_users(&app).await?;

    let contact_b = create!(Contact::factory() {
        firm_id: firm_b.id,
        name: "Cliente Secreto B",
    })
    .await?;

    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Processo Sigiloso B",
    })
    .await?;

    let membership_b = FirmUser::active_in_firm(admin_b.id, firm_b.id)
        .await?
        .expect("membership b");

    let collaborator_profile = Profile::query()
        .filter(Profile::name.eq("Collaborator"))
        .first()
        .await?
        .expect("collaborator profile");

    // Firm A admin cannot read Firm B contact or legal case
    app.get(format!("/erp/crm/contacts/{}", contact_b.id))
        .acting_as(&admin_a)
        .await
        .assert_not_found();

    app.get(format!("/erp/juridico/cases/{}", case_b.id))
        .acting_as(&admin_a)
        .await
        .assert_not_found();

    // Firm A admin cannot mutate Firm B membership
    app.patch(format!("/adm/users/{}", membership_b.id))
        .acting_as(&admin_a)
        .form([("profile_id", collaborator_profile.id.to_string())])
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn rbac_restricts_admin_users_page_and_logs_profile_updates(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _admin_b) = seed_two_firms_and_users(&app).await?;

    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("collaborator");

    let collaborator_membership = FirmUser::active_in_firm(collaborator.id, firm_a.id)
        .await?
        .expect("collaborator membership");

    let supervised_profile = Profile::query()
        .filter(Profile::name.eq("SupervisedLawyer"))
        .first()
        .await?
        .expect("supervised profile");

    // Collaborator cannot access /adm/users
    app.get("/adm/users").acting_as(&collaborator).await.assert_forbidden();

    // Administrator can view /adm/users
    app.get("/adm/users")
        .acting_as(&admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Adm/Users")
        .has("members")
        .has("profiles");

    // Administrator can update collaborator's profile and activity_log is written
    app.patch(format!("/adm/users/{}", collaborator_membership.id))
        .acting_as(&admin_a)
        .form([("profile_id", supervised_profile.id.to_string())])
        .await
        .assert_redirect();

    app.assert_database_has(
        "firm_user",
        json!({
            "id": collaborator_membership.id,
            "profile_id": supervised_profile.id,
        }),
    )
    .await;

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "user_id": admin_a.id,
            "action": "firm_user.profile_updated",
            "subject_id": collaborator.id,
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn creating_contact_scopes_to_firm_and_logs_activity(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _admin_b) = seed_two_firms_and_users(&app).await?;

    app.post("/erp/crm/contacts")
        .acting_as(&admin_a)
        .form([
            ("name", "Maria Silva"),
            ("email", "maria@exemplo.com.br"),
            ("subject", "Consultoria Trabalhista"),
        ])
        .await
        .assert_redirect();

    app.assert_database_has(
        "contacts",
        json!({
            "firm_id": firm_a.id,
            "name": "Maria Silva",
            "source": "manual",
        }),
    )
    .await;

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "user_id": admin_a.id,
            "action": "contact.created",
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn login_dispatches_activity_log_event(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _admin_b) = seed_two_firms_and_users(&app).await?;

    app.post("/login")
        .form([("email", "admin@gammarogoncalves.com.br"), ("password", "password")])
        .await
        .assert_redirect();

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm_a.id,
            "user_id": admin_a.id,
            "action": "auth.login",
        }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn fake_services_and_money_formatting_work(_app: Application) -> laravel::Result<()> {
    let llm = FakeLlmProvider;
    let completion = llm
        .complete(
            ModelTier::Fast,
            &[AgentMessage {
                role: "user".into(),
                content: "Olá".into(),
            }],
        )
        .await?;
    assert_eq!(completion.model, "fake-fast-v1");
    assert!(completion.content.contains("Olá"));

    let whatsapp = FakeWhatsappClient::new("verify-123");
    assert!(whatsapp.verify_webhook_token("verify-123"));
    let msg_id = whatsapp.send_text("5511999999999", "Olá").await?;
    assert_eq!(msg_id, "wamid.fake.1");

    assert_eq!(Money::brl(123456).format_pt_br(), "R$ 1.234,56");

    Ok(())
}

#[laravel::test]
async fn crm_lists_only_matching_contacts_from_the_active_firm(app: Application) -> laravel::Result<()> {
    let (firm, other_firm, admin, _) = seed_two_firms_and_users(&app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: "Contato de triagem" }).await?;
    create!(Contact::factory() { firm_id: other_firm.id, name: "Contato de triagem externo" }).await?;
    create!(Contact::factory() { firm_id: firm.id, name: "Outro contato" }).await?;
    let viewer_without_permissions = User::factory().create().await?;
    let profile = Profile::factory().create().await?;
    create!(FirmUser {
        firm_id: firm.id,
        user_id: viewer_without_permissions.id,
        profile_id: profile.id,
        active: true
    })
    .await?;

    let response = app
        .get("/erp/crm/contacts?q=triagem&type=lead&status=new&source=manual")
        .acting_as(&admin)
        .await;
    response
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Contacts")
        .equals("contacts.total", 1)
        .equals("contacts.data.0.id", contact.id);

    app.get("/erp/crm/contacts")
        .acting_as(&viewer_without_permissions)
        .await
        .assert_forbidden();
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&viewer_without_permissions)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn legal_triage_fields_are_restricted_to_lawyer_profiles(app: Application) -> laravel::Result<()> {
    let (firm, _, _, _) = seed_two_firms_and_users(&app).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();

    // EOAB arts. 1º II and 3º §2º: collaborators only register basic contact details.
    app.get("/erp/crm/triagem")
        .acting_as(&collaborator)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/Triage")
        .equals("legal_triage", false);
    app.post("/erp/crm/contacts")
        .acting_as(&collaborator)
        .form([
            ("name", "Ana"),
            ("email", "ana@example.com"),
            ("subject", "Assunto restrito"),
            ("description", "Descrição restrita"),
            ("service_sensitive_data", "1"),
        ])
        .await
        .assert_redirect();

    app.assert_database_has(
        "contacts",
        json!({
            "firm_id": firm.id, "name": "Ana", "subject": null, "description": null, "legal_basis": "lgpd_7_v",
        }),
    )
    .await;
    app.assert_database_missing("contact_consents", json!({ "firm_id": firm.id }))
        .await;

    app.get("/erp/crm/triagem")
        .acting_as(&supervised)
        .await
        .assert_forbidden();
    app.post("/erp/crm/contacts")
        .acting_as(&supervised)
        .form([("name", "Ana")])
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn consent_revocation_preserves_grant_and_is_firm_scoped(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, foreign_admin) = seed_two_firms_and_users(&app).await?;
    app.post("/erp/crm/contacts")
        .acting_as(&admin)
        .form([
            ("name", "Ana"),
            ("email", "ana@example.com"),
            ("subject", "Consulta"),
            ("description", "Descrição"),
            ("channel", "telefone"),
            ("service_sensitive_data", "1"),
            ("newsletter", "1"),
            ("consent_text_version", "2026-12-04.v1"),
        ])
        .await
        .assert_redirect();

    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq("ana@example.com"))
        .first()
        .await?
        .unwrap();
    let path = format!("/erp/crm/contacts/{}/consents/service_sensitive_data", contact.id);
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&foreign_admin)
        .await
        .assert_not_found();
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    app.delete(&path).acting_as(&supervised).await.assert_forbidden();
    app.delete(&path).acting_as(&foreign_admin).await.assert_not_found();
    for _ in 0..2 {
        app.delete(&path).acting_as(&admin).await.assert_redirect();
    }

    // LGPD art. 8º §§2º and 5º: revocation is distinct from grant evidence and stops consent-based processing.
    for status in ["active", "revoked"] {
        app.assert_database_has(
            "contact_consents",
            json!({
                "contact_id": contact.id, "purpose": "service_sensitive_data", "status": status,
            }),
        )
        .await;
    }
    app.assert_database_count("contact_consents", 3).await;
    app.assert_database_has(
        "contacts",
        json!({ "id": contact.id, "description": null, "subject": null }),
    )
    .await;
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/ContactDetail")
        .equals("consents.0.status", "revoked")
        .equals("consents.1.status", "active");

    // LGPD art. 8º §2º: the grant remains auditable even through attempted direct writes.
    let rewrite: laravel::Result<()> = laravel::db::transaction(async |tx| {
        tx.query("UPDATE contact_consents SET text_version = 'edited' WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm.id)
            .bind(contact.id)
            .statement()
            .await?;
        Ok(())
    })
    .await;
    assert!(rewrite.unwrap_err().to_string().contains("append-only"));
    Ok(())
}
