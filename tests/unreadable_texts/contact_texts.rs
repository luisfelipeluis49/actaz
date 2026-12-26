use app::services::lgpd_requests::export::{build_contact_export_package, render_readable_summary};

use super::*;

const ASSISTANT_EMAIL: &str = "supervisionado@gammarogoncalves.com.br";
const NOT_READABLE: &str = "Este dado está guardado, mas não pôde ser lido.";

/// A contact with an opportunity that the supervised member assists on, whose subject is under a lost key. Gives the opportunity and the ciphertext too.
async fn contact(app: &Application, office: &Office) -> laravel::Result<(Contact, i64, String)> {
    app.post("/erp/crm/contacts")
        .acting_as(&office.admin)
        .form([("name", "Pessoa do Relato")])
        .await
        .assert_redirect();
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(office.firm.id) & Contact::name.eq("Pessoa do Relato"))
        .first_or_fail()
        .await?;
    let opportunity = db::query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title, responsible_member_id, assistant_membership_id)
         SELECT {office.firm.id}, {contact.id}, s.id, 'Consulta', m.supervisor_membership_id, m.id
         FROM funnel_stages s, firm_user m JOIN users u ON u.id = m.user_id
         WHERE s.firm_id = {office.firm.id} AND m.firm_id = {office.firm.id} AND u.email = {ASSISTANT_EMAIL}
         ORDER BY s.position LIMIT 1 RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("opportunity");
    let subject = lost()?;
    let description = laravel::crypt::encrypt_string("Relato que se lê")?;
    db::query!("UPDATE contacts SET subject = {subject}, description = {description} WHERE id = {contact.id}")
        .update()
        .await?;
    Ok((contact, opportunity, subject))
}

async fn stored_subject(contact: &Contact) -> laravel::Result<Option<String>> {
    db::query!("SELECT subject FROM contacts WHERE id = {contact.id}")
        .scalar::<String>()
        .await
}

#[laravel::test]
async fn the_page_opens_and_names_the_lost_text(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (contact, _, _) = contact(&app, &office).await?;
    let page = app
        .get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&office.admin)
        .await;
    page.assert_ok().assert_nothing_reported();
    page.assert_inertia()
        .equals("subject", Value::Null)
        .equals("description", "Relato que se lê")
        .equals("unreadable_texts", json!(["subject"]));
    app.get("/erp/crm/contacts")
        .acting_as(&office.admin)
        .await
        .assert_ok()
        .assert_see("Pessoa do Relato");
    Ok(())
}

/// Who may not read the triage is not told that a text of it is lost.
#[laravel::test]
async fn the_fault_is_told_only_to_those_who_read_the_triage(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (contact, _, _) = contact(&app, &office).await?;
    let clerk = crate::common::members::member_with_permissions(&office.firm, &["crm.contacts.view"]).await?;
    app.get(format!("/erp/crm/contacts/{}", contact.id))
        .acting_as(&clerk)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("subject", Value::Null)
        .equals("unreadable_texts", json!([]));
    Ok(())
}

#[laravel::test]
async fn the_triage_keeps_the_lost_text_until_somebody_types_another(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (contact, opportunity, lost) = contact(&app, &office).await?;
    let assistant = seeded_user(ASSISTANT_EMAIL).await?;
    let triage = |data: Value| {
        app.patch(format!("/erp/crm/oportunidades/{opportunity}/triagem"))
            .acting_as(&assistant)
            .json(data)
    };

    triage(json!({ "subject": "", "description": "Relato novo" }))
        .await
        .assert_redirect();
    assert_eq!(stored_subject(&contact).await?.as_deref(), Some(lost.as_str()));
    let kept = Contact::find_or_fail(contact.id).await?;
    assert_eq!(kept.read_description(), Ok(Some("Relato novo")));

    for field in ["subject", "description"] {
        triage(json!({ field: PLACEHOLDER })).await.assert_invalid(&[field]);
    }
    assert_eq!(stored_subject(&contact).await?.as_deref(), Some(lost.as_str()));

    triage(json!({ "subject": "Assunto novo", "description": "Relato novo" }))
        .await
        .assert_redirect();
    let repaired = Contact::find_or_fail(contact.id).await?;
    assert_eq!(repaired.read_subject(), Ok(Some("Assunto novo")));
    Ok(())
}

/// The other edits of a contact do not touch the column at all.
#[laravel::test]
async fn editing_the_contact_keeps_the_lost_text(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (contact, _, lost) = contact(&app, &office).await?;
    let path = format!("/erp/crm/contacts/{}", contact.id);
    let page = app.get(format!("{path}/editar")).acting_as(&office.admin).await;
    let page = page.assert_ok().assert_inertia();
    let revision = page.prop("client.revision").cloned().expect("revision");
    app.put(&path)
        .acting_as(&office.admin)
        .json(json!({ "name": "Pessoa Renomeada", "kind": "person", "revision": revision }))
        .await
        .assert_redirect();
    assert_eq!(Contact::find_or_fail(contact.id).await?.name, "Pessoa Renomeada");
    assert_eq!(stored_subject(&contact).await?.as_deref(), Some(lost.as_str()));
    Ok(())
}

#[laravel::test]
async fn the_export_for_the_person_says_that_the_text_could_not_be_read(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (contact, _, _) = contact(&app, &office).await?;
    let package = build_contact_export_package(office.firm.id, contact.id).await?;
    let text = render_readable_summary(&package);
    let json = serde_json::to_string(&package)?;
    for answer in [&text, &json] {
        assert!(answer.contains(NOT_READABLE), "{answer}");
        assert!(!answer.contains(PLACEHOLDER));
    }
    assert!(json.contains("Relato que se lê"), "what can be read is there");
    Ok(())
}

/// One entry of the timeline is lost; the others and the page stay, and the same words typed again are a new entry.
#[laravel::test]
async fn the_timeline_opens_with_a_lost_entry(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (contact, _, _) = contact(&app, &office).await?;
    let path = format!("/erp/crm/contacts/{}", contact.id);
    for (time, summary) in [("10:00", "Primeira ligação"), ("11:00", "Segunda ligação")] {
        app.post(format!("{path}/interactions"))
            .acting_as(&office.admin)
            .json(json!({
                "kind": "nota", "direction": "interna", "occurred_at": format!("2026-12-01T{time}"), "summary": summary,
            }))
            .await
            .assert_redirect();
    }
    let first =
        db::query!("SELECT min(id) FROM contact_interactions WHERE contact_id = {contact.id} AND kind = 'nota'")
            .scalar::<i64>()
            .await?
            .expect("entry");
    crate::common::encrypted::lose("contact_interactions", "summary", first).await?;
    let page = app.get(&path).acting_as(&office.admin).await;
    page.assert_ok().assert_nothing_reported();
    page.assert_see("Segunda ligação").assert_see(PLACEHOLDER);
    Ok(())
}
