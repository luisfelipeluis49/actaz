use super::seed_two_firms_and_users;
use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::services::agents::{
    AgentMessage, AgentTurn, CompletionRequest, FakeLlmProvider, LlmProvider, MessageRole, ModelTier,
};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient};
use app::support::money::Money;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn cross_tenant_reads_and_writes_are_blocked(app: Application) -> laravel::Result<()> {
    let (_firm_a, firm_b, admin_a, admin_b) = seed_two_firms_and_users().await?;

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

    assert_firm_b_records_are_hidden(&app, &admin_a, &contact_b, &case_b).await;

    // Firm A admin cannot mutate Firm B membership
    app.patch(format!("/adm/users/{}", membership_b.id))
        .acting_as(&admin_a)
        .form([
            ("profile_id", collaborator_profile.id.to_string()),
            ("revision", membership_b.revision.to_string()),
        ])
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn rbac_restricts_admin_users_page_and_logs_profile_updates(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _admin_b) = seed_two_firms_and_users().await?;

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

    assert_users_page_is_admin_only(&app, &admin_a, &collaborator).await;

    // Administrator can update collaborator's profile and activity_log is written
    update_collaborator_profile(&app, &admin_a, &collaborator_membership, &supervised_profile).await;

    assert_profile_update_is_logged(
        &app,
        &firm_a,
        &admin_a,
        &collaborator,
        &collaborator_membership,
        &supervised_profile,
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn creating_contact_scopes_to_firm_and_logs_activity(app: Application) -> laravel::Result<()> {
    let (firm_a, _firm_b, admin_a, _admin_b) = seed_two_firms_and_users().await?;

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
    let (firm_a, _firm_b, admin_a, _admin_b) = seed_two_firms_and_users().await?;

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

    let entry = app::models::ActivityLog::query()
        .filter(
            app::models::ActivityLog::firm_id.eq(Some(firm_a.id))
                & app::models::ActivityLog::user_id.eq(Some(admin_a.id))
                & app::models::ActivityLog::action.eq("auth.login"),
        )
        .first_or_fail()
        .await?;
    assert_eq!(entry.metadata["user_id"], json!(admin_a.id));
    assert!(entry.metadata.get("email").is_none());

    Ok(())
}

async fn assert_firm_b_records_are_hidden(app: &Application, admin_a: &User, contact_b: &Contact, case_b: &LegalCase) {
    // Firm A admin cannot read Firm B contact or legal case
    app.get(format!("/erp/crm/contacts/{}", contact_b.id))
        .acting_as(admin_a)
        .await
        .assert_not_found();

    app.get(format!("/erp/juridico/cases/{}", case_b.id))
        .acting_as(admin_a)
        .await
        .assert_not_found();
}

async fn assert_users_page_is_admin_only(app: &Application, admin_a: &User, collaborator: &User) {
    // Collaborator cannot access /adm/users
    app.get("/adm/users").acting_as(collaborator).await.assert_forbidden();

    // Administrator can view /adm/users
    app.get("/adm/users")
        .acting_as(admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Adm/Users")
        .has("members")
        .has("profiles");
}

async fn update_collaborator_profile(app: &Application, admin_a: &User, membership: &FirmUser, profile: &Profile) {
    app.patch(format!("/adm/users/{}", membership.id))
        .acting_as(admin_a)
        .form([
            ("profile_id", profile.id.to_string()),
            ("revision", membership.revision.to_string()),
        ])
        .await
        .assert_redirect();
}

async fn assert_profile_update_is_logged(
    app: &Application,
    firm: &Firm,
    admin: &User,
    collaborator: &User,
    membership: &FirmUser,
    profile: &Profile,
) {
    app.assert_database_has(
        "firm_user",
        json!({
            "id": membership.id,
            "profile_id": profile.id,
        }),
    )
    .await;

    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm.id,
            "user_id": admin.id,
            "action": "firm_user.profile_updated",
            "subject_id": collaborator.id,
        }),
    )
    .await;
}

#[laravel::test]
async fn fake_services_and_money_formatting_work(_: Application) -> laravel::Result<()> {
    let llm = FakeLlmProvider;
    let completion = llm
        .complete(&CompletionRequest {
            tier: ModelTier::Fast,
            turns: vec![AgentTurn::Message(AgentMessage::text(MessageRole::User, "Olá"))],
            tools: Vec::new(),
            options: Default::default(),
        })
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    assert_eq!(completion.model, "fake-fast-v1");
    assert!(completion.content.contains("Olá"));

    let whatsapp = FakeWhatsappClient::new("verify-123");
    assert!(whatsapp.verify_webhook_token("verify-123"));
    let msg_id = whatsapp.send_text("5511999999999", "Olá").await?;
    assert_eq!(msg_id, "wamid.fake.1");

    assert_eq!(Money::brl(123456).format_pt_br(), "R$ 1.234,56");

    Ok(())
}
