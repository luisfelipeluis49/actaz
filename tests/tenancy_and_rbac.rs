use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::seeders;
use app::services::agents::{
    AgentMessage, AgentTurn, CompletionRequest, FakeLlmProvider, LlmProvider, MessageRole, ModelTier,
};
use app::services::whatsapp::{FakeWhatsappClient, WhatsappClient};
use app::support::money::Money;
use laravel::model::{create, update};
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
        .form([
            ("profile_id", supervised_profile.id.to_string()),
            ("revision", collaborator_membership.revision.to_string()),
        ])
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

    app.get("/erp/crm/contacts")
        .acting_as(&viewer_without_permissions)
        .await
        .assert_forbidden();
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&viewer_without_permissions)
        .await
        .assert_forbidden();

    // The list projection can still read contact metadata when triage ciphertext cannot be opened.
    laravel::db::query!("UPDATE contacts SET subject = 'unreadable' WHERE firm_id = {firm.id} AND id = {contact.id}")
        .update()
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

    let mut contact = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq("ana@example.com"))
        .first()
        .await?
        .unwrap();
    app.post(format!("/erp/crm/contacts/{}/interactions", contact.id))
        .acting_as(&admin)
        .form(INTERACTION)
        .await
        .assert_redirect();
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
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let response = app.delete(&path).acting_as(&collaborator).follow_redirects().await;
    assert!(response.assert_ok().assert_inertia().page().clear_history);
    app.delete(&path).acting_as(&collaborator).await.assert_redirect();

    // LGPD art. 6º III: clear summaries on plain leads while retaining the interaction record.
    app.assert_database_has(
        "contact_interactions",
        json!({
            "firm_id": firm.id, "contact_id": contact.id, "summary": null, "kind": "nota",
        }),
    )
    .await;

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
        "contact_consents",
        json!({"firm_id": firm.id, "contact_id": contact.id, "status": "revoked", "disposition": "cleared"}),
    )
    .await;
    app.assert_database_has(
        "activity_log",
        json!({
            "firm_id": firm.id, "user_id": collaborator.id, "action": "contact.consent_revoked",
            "subject_type": "contact", "subject_id": contact.id,
            "metadata": {"purpose": "service_sensitive_data", "disposition": "cleared"},
        }),
    )
    .await;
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

    update!(contact { contact_type: "client" }).await?;
    app.post(format!("/erp/crm/contacts/{}/interactions", contact.id))
        .acting_as(&admin)
        .form(INTERACTION)
        .await
        .assert_redirect();

    let replay = laravel::db::transaction(async |tx| {
        tx.query(
            "SELECT set_config('actaz.contact_interaction_revocation', id::text, true)
             FROM contact_consents
             WHERE firm_id = $1 AND contact_id = $2
               AND purpose = 'service_sensitive_data' AND disposition = 'cleared'",
        )
        .bind(firm.id)
        .bind(contact.id)
        .scalar::<String>()
        .await?
        .expect("the earlier revocation was recorded");

        tx.query(
            "UPDATE contact_interactions AS interaction
             SET summary = NULL, summary_cleared_by_id = revocation.id
             FROM contact_consents AS revocation
             WHERE interaction.firm_id = $1 AND interaction.contact_id = $2
               AND interaction.summary IS NOT NULL
               AND revocation.firm_id = interaction.firm_id AND revocation.contact_id = interaction.contact_id
               AND revocation.purpose = 'service_sensitive_data' AND revocation.disposition = 'cleared'",
        )
        .bind(firm.id)
        .bind(contact.id)
        .statement()
        .await
    })
    .await;
    assert!(replay.unwrap_err().to_string().contains("append-only"));
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("interactions.data.0.summary", "Private legal summary")
        .equals("interactions.data.1.summary", serde_json::Value::Null);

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

    let null_revocation: laravel::Result<()> = laravel::db::transaction(async |tx| {
        tx.query(
            "INSERT INTO contact_consents
                   (firm_id, contact_id, purpose, status, text_version, text_hash, recorded_at, channel, grant_id)
                  SELECT firm_id, contact_id, purpose, 'revoked', text_version, text_hash, now(), 'staff', id
                  FROM contact_consents WHERE firm_id = $1 AND contact_id = $2 AND purpose = 'newsletter'",
        )
        .bind(firm.id)
        .bind(contact.id)
        .statement()
        .await?;
        Ok(())
    })
    .await;
    assert!(
        null_revocation
            .unwrap_err()
            .to_string()
            .contains("contact_consents_check")
    );

    Ok(())
}

#[laravel::test]
async fn sensitive_consent_revocation_retains_text_for_clients_and_case_contacts(
    app: Application,
) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users(&app).await?;
    for (name, converted) in [("Converted client", true), ("Case-linked lead", false)] {
        app.post("/erp/crm/contacts")
            .acting_as(&admin)
            .form([
                ("name", name),
                ("subject", "Consulta"),
                ("description", "Descrição"),
                ("channel", "telefone"),
                ("service_sensitive_data", "1"),
                ("consent_text_version", "2026-12-04.v1"),
            ])
            .await
            .assert_redirect();

        let contact = Contact::query()
            .filter(Contact::firm_id.eq(firm.id) & Contact::name.eq(name))
            .first_or_fail()
            .await?;
        assert_eq!(contact.contact_type, "lead");
        if converted {
            // The retention ground is the won matter, not the contact type.
            let won = laravel::db::query!(
                "SELECT stage.id FROM funnel_stages AS stage WHERE stage.firm_id = {firm.id} AND stage.kind = 'won'"
            )
            .scalar::<i64>()
            .await?
            .unwrap();
            let opportunity = laravel::db::query!(
                "SELECT id FROM opportunities WHERE firm_id = {firm.id} AND contact_id = {contact.id}"
            )
            .scalar::<i64>()
            .await?
            .unwrap();
            app.patch(format!("/erp/crm/funil/oportunidades/{opportunity}/etapa"))
                .acting_as(&admin)
                .form([("stage_id", won.to_string())])
                .await
                .assert_redirect();
        } else {
            create!(LegalCase::factory() {
                firm_id: firm.id,
                contact_id: Some(contact.id),
            })
            .await?;
        }

        let detail = format!("/erp/crm/contacts/{}", contact.id);
        app.post(format!("{detail}/interactions"))
            .acting_as(&admin)
            .form(INTERACTION)
            .await
            .assert_redirect();
        app.delete(format!("{detail}/consents/service_sensitive_data"))
            .acting_as(&admin)
            .await
            .assert_redirect();

        // LGPD art. 11, II, d: processing for the exercise of rights has a basis after revocation.
        app.assert_database_has(
            "contact_consents",
            json!({
                "firm_id": firm.id, "contact_id": contact.id, "status": "revoked",
                "disposition": "retained_art_11_ii_d",
            }),
        )
        .await;
        app.get(detail)
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("subject", "Consulta")
            .equals("description", "Descrição")
            .equals("interactions.data.0.summary", "Private legal summary");
    }
    Ok(())
}

#[laravel::test]
async fn crm_encrypts_history_on_sensitive_pages_and_clears_it_on_logout(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users(&app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    for path in [
        "/erp/crm/triagem".to_owned(),
        format!("/erp/crm/contacts/{}", contact.id),
    ] {
        let response = app.get(path).acting_as(&admin).await;
        let page = response
            .assert_ok()
            .assert_header_contains("Cache-Control", "no-store")
            .assert_inertia();
        assert!(page.page().encrypt_history);
    }
    let login = app
        .post("/login")
        .form([("email", admin.email.as_str()), ("password", "password")])
        .await;
    login.assert_redirect();
    let logout = app.post("/logout").with_cookies_from(&login).follow_redirects().await;
    assert!(
        logout
            .assert_ok()
            .assert_inertia()
            .component("Auth/Login")
            .page()
            .clear_history
    );
    Ok(())
}

const INTERACTION: [(&str, &str); 4] = [
    ("kind", "nota"),
    ("direction", "interna"),
    ("occurred_at", "2026-12-01T23:00"),
    ("summary", "Private legal summary"),
];

#[laravel::test]
async fn crm_interactions_are_scoped_and_corrections_are_append_only(app: Application) -> laravel::Result<()> {
    let (firm, other_firm, admin, other_admin) = seed_two_firms_and_users(&app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let other_contact = create!(Contact::factory() { firm_id: other_firm.id }).await?;
    let detail = format!("/erp/crm/contacts/{}", contact.id);
    let store = format!("{detail}/interactions");

    app.post(&store)
        .acting_as(&admin)
        .form(INTERACTION)
        .await
        .assert_redirect();
    let id = laravel::db::query!(
        "SELECT id FROM contact_interactions WHERE firm_id = {firm.id} AND contact_id = {contact.id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let correction = id.to_string();
    app.get(&detail).acting_as(&other_admin).await.assert_not_found();
    app.post(&store)
        .acting_as(&other_admin)
        .form(INTERACTION)
        .await
        .assert_not_found();
    app.post(&store)
        .acting_as(&other_admin)
        .json(json!({ "summary": false }))
        .await
        .assert_not_found();
    app.post(format!("/erp/crm/contacts/{}/interactions", other_contact.id))
        .acting_as(&other_admin)
        .json(json!({ "corrects_interaction_id": id, "summary": false }))
        .await
        .assert_not_found();
    for (actor, url) in [
        (&other_admin, store.clone()),
        (
            &other_admin,
            format!("/erp/crm/contacts/{}/interactions", other_contact.id),
        ),
    ] {
        app.post(url)
            .acting_as(actor)
            .form(
                INTERACTION
                    .into_iter()
                    .chain([("corrects_interaction_id", correction.as_str())])
                    .collect::<Vec<_>>(),
            )
            .await
            .assert_not_found();
    }

    let mut corrected = INTERACTION;
    corrected[2].1 = "2026-12-02T09:00";
    corrected[3].1 = "Corrected legal summary";
    app.post(&store)
        .acting_as(&admin)
        .form(
            corrected
                .into_iter()
                .chain([("corrects_interaction_id", correction.as_str())])
                .collect::<Vec<_>>(),
        )
        .await
        .assert_redirect();
    app.post(&store)
        .acting_as(&admin)
        .from(&detail)
        .form(
            corrected
                .into_iter()
                .chain([("corrects_interaction_id", correction.as_str())])
                .collect::<Vec<_>>(),
        )
        .await
        .assert_invalid(&["corrects_interaction_id"]);
    let response = app.get(&detail).acting_as(&admin).await;
    response
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_inertia()
        .equals("interactions.data.0.corrects_interaction_id", id)
        .equals("interactions.data.0.summary", "Corrected legal summary")
        .equals("interactions.data.1.corrected", true)
        .equals("interactions.data.1.summary", "Private legal summary");
    let inertia = response.assert_inertia();
    let page = inertia.page();
    assert!(page.encrypt_history);
    assert_eq!(
        page.props["interactions"]["data"][1]["occurred_at"]
            .as_str()
            .unwrap()
            .parse::<laravel::time::Timestamp>()?,
        "2026-12-02T02:00:00Z".parse::<laravel::time::Timestamp>()?,
    );

    let ciphertext =
        laravel::db::query!("SELECT summary FROM contact_interactions WHERE firm_id = {firm.id} AND id = {id}")
            .scalar::<String>()
            .await?
            .unwrap();
    assert!(!ciphertext.contains("Private legal summary"));
    app.assert_database_has("activity_log", json!({
        "firm_id": firm.id, "user_id": admin.id, "action": "contact.interaction_logged",
        "subject_id": id, "metadata": { "contact_id": contact.id, "direction": "interna", "corrects_interaction_id": null },
    })).await;

    for statement in [
        "UPDATE contact_interactions SET direction = 'saida' WHERE firm_id = $1 AND id = $2",
        "DELETE FROM contact_interactions WHERE firm_id = $1 AND id = $2",
    ] {
        let result =
            laravel::db::transaction(async |tx| tx.query(statement).bind(firm.id).bind(id).statement().await).await;
        assert!(result.unwrap_err().to_string().contains("append-only"));
    }
    let missing_revocation = laravel::db::transaction(async |tx| {
        tx.query("UPDATE contact_interactions SET summary = NULL WHERE firm_id = $1 AND id = $2")
            .bind(firm.id)
            .bind(id)
            .statement()
            .await
    })
    .await;
    assert!(missing_revocation.unwrap_err().to_string().contains("check constraint"));

    let result = laravel::db::transaction(async |tx| tx.query("TRUNCATE contact_interactions").statement().await).await;
    assert!(result.unwrap_err().to_string().contains("append-only"));
    Ok(())
}

#[laravel::test]
async fn crm_interactions_reject_nonunique_local_times(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users(&app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let store = format!("/erp/crm/contacts/{}/interactions", contact.id);

    for local_time in ["2018-11-04T00:30", "2019-02-16T23:30"] {
        app.post(&store)
            .acting_as(&admin)
            .json(json!({
                "kind": "nota",
                "direction": "interna",
                "occurred_at": local_time,
                "summary": "Private legal summary",
            }))
            .await
            .assert_status(422)
            .assert_json_path(
                "errors.occurred_at.0",
                "Escolha um horário que exista e não se repita no fuso de São Paulo.",
            );
    }
    app.assert_database_missing(
        "contact_interactions",
        json!({ "firm_id": firm.id, "contact_id": contact.id }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn crm_interactions_limit_collaborators_to_administrative_work(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users(&app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let detail = format!("/erp/crm/contacts/{}", contact.id);
    let store = format!("{detail}/interactions");
    let mut legal_call = INTERACTION;
    legal_call[0].1 = "ligacao";
    legal_call[1].1 = "saida";
    app.post(&store)
        .acting_as(&admin)
        .form(legal_call)
        .await
        .assert_redirect();

    // EOAB art. 1º II: legal advice is reserved to lawyers. LGPD art. 6º III: expose only necessary metadata.
    for (kind, direction, scheduling, allowed) in [
        ("ligacao", "entrada", "1", false),
        ("email", "saida", "0", false),
        ("reuniao", "saida", "1", false),
        ("nota", "interna", "0", false),
        ("whatsapp", "saida", "1", false),
        ("ligacao", "saida", "1", true),
        ("email", "saida", "1", true),
        ("agendamento", "interna", "0", true),
        ("documentos", "entrada", "0", true),
    ] {
        let response = app
            .post(&store)
            .acting_as(&collaborator)
            .from(&detail)
            .form([
                ("kind", kind),
                ("direction", direction),
                ("for_scheduling", scheduling),
                ("occurred_at", "2026-12-01T22:00"),
                ("summary", "Administrative summary"),
            ])
            .await;
        if allowed {
            response.assert_redirect();
        } else {
            response.assert_invalid(&["kind"]);
        }
    }
    // A supervised member must link the entry to an opportunity they assist (ADR 0032).
    app.post(&store)
        .acting_as(&supervised)
        .form(INTERACTION)
        .await
        .assert_invalid(&["opportunity_id"]);
    let response = app.get(&detail).acting_as(&collaborator).await;
    let inertia = response.assert_ok().assert_inertia();
    inertia
        .equals("interactions.data.0.kind", "ligacao")
        .equals("interactions.data.1.summary", "Administrative summary");
    let page = inertia.page();
    let restricted = page.props["interactions"]["data"][0].as_object().unwrap();
    assert_eq!(restricted.len(), 3);
    assert!(restricted.contains_key("author"));
    assert!(restricted.contains_key("occurred_at"));
    assert!(!serde_json::to_string(&page.props)?.contains("Private legal summary"));

    let id = laravel::db::query!(
        "SELECT min(id) FROM contact_interactions WHERE firm_id = {firm.id} AND contact_id = {contact.id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap()
    .to_string();
    app.post(&store)
        .acting_as(&collaborator)
        .form(
            INTERACTION
                .into_iter()
                .chain([("corrects_interaction_id", id.as_str())])
                .collect::<Vec<_>>(),
        )
        .await
        .assert_not_found();
    app.get(&detail)
        .acting_as(&supervised)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_log_interactions", false);
    Ok(())
}

#[laravel::test]
async fn crm_interactions_paginate_and_signal_inbound_replies(app: Application) -> laravel::Result<()> {
    use app::events::ContactInteractionLogged;

    let (firm, _, admin, _) = seed_two_firms_and_users(&app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let detail = format!("/erp/crm/contacts/{}", contact.id);
    let summary = laravel::crypt::encrypt_string("Older entry")?;
    let oldest_id = laravel::db::query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
         SELECT {firm.id}, {contact.id}, {admin.id}, 'nota', 'interna', '2026-12-01T00:00:00Z', {summary}
         FROM generate_series(1, 20) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let events = laravel::event::fake().only::<ContactInteractionLogged>();
    let mut inbound = INTERACTION;
    inbound[0].1 = "email";
    inbound[1].1 = "entrada";
    app.post(format!("{detail}/interactions"))
        .acting_as(&admin)
        .form(inbound)
        .await
        .assert_redirect();
    events.assert_dispatched_times::<ContactInteractionLogged>(1);
    events.assert_dispatched_where::<ContactInteractionLogged>(|event| {
        event.firm_id == firm.id
            && event.contact_id == contact.id
            && event.direction == "entrada"
            && event.corrects_interaction_id.is_none()
    });

    let first = app.get(&detail).acting_as(&admin).await;
    let first_inertia = first.assert_ok().assert_inertia();
    first_inertia.equals("interactions.data.0.direction", "entrada");
    let page = &first_inertia.page().props["interactions"];
    assert_eq!(page["data"].as_array().unwrap().len(), 20);
    let next = page["next_page_url"].as_str().unwrap();
    assert!(next.ends_with("?page=2"));

    let second = app.get(format!("{detail}?page=2")).acting_as(&admin).await;
    let second_inertia = second.assert_ok().assert_inertia();
    second_inertia
        .equals("interactions.data.0.id", oldest_id)
        .equals("interactions.next_page_url", serde_json::Value::Null);
    assert_eq!(
        second_inertia.page().props["interactions"]["data"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    Ok(())
}
