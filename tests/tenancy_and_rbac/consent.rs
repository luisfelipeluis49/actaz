use super::{INTERACTION, seed_two_firms_and_users};
use app::models::{Contact, Firm, LegalCase, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

#[laravel::test]
async fn consent_revocation_preserves_grant_and_is_firm_scoped(app: Application) -> laravel::Result<()> {
    let (firm, _, admin, foreign_admin) = seed_two_firms_and_users().await?;
    let mut contact = create_sensitive_lead(&app, &firm, &admin).await?;
    post_interaction(&app, &admin, &contact).await;
    let collaborator = assert_revocation_access_rules(&app, &contact, &foreign_admin).await?;
    assert_revoked_lead_is_cleared(&app, &firm, &admin, &contact, &collaborator).await;

    update!(contact { contact_type: "client" }).await?;
    assert_cleared_summaries_are_append_only(&app, &firm, &admin, &contact).await;
    assert_direct_consent_writes_are_rejected(&firm, &contact).await;
    Ok(())
}

#[laravel::test]
async fn sensitive_consent_revocation_retains_text_for_clients_and_case_contacts(
    app: Application,
) -> laravel::Result<()> {
    let (firm, _, admin, _) = seed_two_firms_and_users().await?;
    for (name, converted) in [("Converted client", true), ("Case-linked lead", false)] {
        let contact = create_consent_lead(&app, &firm, &admin, name).await?;
        assert_eq!(contact.contact_type, "lead");
        if converted {
            // The retention ground is the won matter, not the contact type.
            move_opportunity_to_won(&app, &firm, &admin, &contact).await?;
        } else {
            create!(LegalCase::factory() {
                firm_id: firm.id,
                contact_id: Some(contact.id),
            })
            .await?;
        }

        post_interaction(&app, &admin, &contact).await;
        app.delete(format!(
            "/erp/crm/contacts/{}/consents/service_sensitive_data",
            contact.id
        ))
        .acting_as(&admin)
        .await
        .assert_redirect();
        assert_retained_after_revocation(&app, &firm, &admin, &contact).await;
    }
    Ok(())
}

async fn create_sensitive_lead(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<Contact> {
    app.post("/erp/crm/contacts")
        .acting_as(admin)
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

    Ok(Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::email.eq("ana@example.com"))
        .first()
        .await?
        .unwrap())
}

async fn create_consent_lead(app: &Application, firm: &Firm, admin: &User, name: &str) -> laravel::Result<Contact> {
    app.post("/erp/crm/contacts")
        .acting_as(admin)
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

    Ok(Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::name.eq(name))
        .first_or_fail()
        .await?)
}

async fn post_interaction(app: &Application, admin: &User, contact: &Contact) {
    app.post(format!("/erp/crm/contacts/{}/interactions", contact.id))
        .acting_as(admin)
        .form(INTERACTION)
        .await
        .assert_redirect();
}

async fn move_opportunity_to_won(
    app: &Application,
    firm: &Firm,
    admin: &User,
    contact: &Contact,
) -> laravel::Result<()> {
    let won = laravel::db::query!(
        "SELECT stage.id FROM funnel_stages AS stage WHERE stage.firm_id = {firm.id} AND stage.kind = 'won'"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let opportunity =
        laravel::db::query!("SELECT id FROM opportunities WHERE firm_id = {firm.id} AND contact_id = {contact.id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    app.patch(format!("/erp/crm/funil/oportunidades/{opportunity}/etapa"))
        .acting_as(admin)
        .form([("stage_id", won.to_string())])
        .await
        .assert_redirect();
    Ok(())
}

async fn assert_retained_after_revocation(app: &Application, firm: &Firm, admin: &User, contact: &Contact) {
    let detail = format!("/erp/crm/contacts/{}", contact.id);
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
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("subject", "Consulta")
        .equals("description", "Descrição")
        .equals("interactions.data.0.summary", "Private legal summary");
}

async fn assert_revocation_access_rules(
    app: &Application,
    contact: &Contact,
    foreign_admin: &User,
) -> laravel::Result<User> {
    let path = format!("/erp/crm/contacts/{}/consents/service_sensitive_data", contact.id);
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(foreign_admin)
        .await
        .assert_not_found();
    let supervised = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first()
        .await?
        .unwrap();
    app.delete(&path).acting_as(&supervised).await.assert_forbidden();
    app.delete(&path).acting_as(foreign_admin).await.assert_not_found();
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    let response = app.delete(&path).acting_as(&collaborator).follow_redirects().await;
    assert!(response.assert_ok().assert_inertia().page().clear_history);
    app.delete(&path).acting_as(&collaborator).await.assert_redirect();
    Ok(collaborator)
}

async fn assert_revoked_lead_is_cleared(
    app: &Application,
    firm: &Firm,
    admin: &User,
    contact: &Contact,
    collaborator: &User,
) {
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
    assert_revocation_is_audited(app, firm, admin, contact, collaborator).await;
}

async fn assert_revocation_is_audited(
    app: &Application,
    firm: &Firm,
    admin: &User,
    contact: &Contact,
    collaborator: &User,
) {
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
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Crm/ContactDetail")
        .equals("consents.0.status", "revoked")
        .equals("consents.1.status", "active");
}

async fn assert_cleared_summaries_are_append_only(app: &Application, firm: &Firm, admin: &User, contact: &Contact) {
    post_interaction(app, admin, contact).await;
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
        .acting_as(admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("interactions.data.0.summary", "Private legal summary")
        .equals("interactions.data.1.summary", serde_json::Value::Null);
}

async fn assert_direct_consent_writes_are_rejected(firm: &Firm, contact: &Contact) {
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
}
