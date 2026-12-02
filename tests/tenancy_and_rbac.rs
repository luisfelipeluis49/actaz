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
