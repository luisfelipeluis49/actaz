//! `buscar_contatos`: who it finds, and that it never returns a document, a phone number or an e-mail address.

use super::{Desk, assert_not_disclosed, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use app::models::{Contact, Firm};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const TOOL: &str = "buscar_contatos";
const EMAIL: &str = "marina.prado@example.test";
const PHONE: &str = "+5511987654321";

async fn seed_contact(firm_id: i64, name: &str, contact_type: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id: firm_id,
        name: name.to_string(),
        contact_type: contact_type.to_string(),
        email: Some(EMAIL.to_string()),
        phone: Some(PHONE.to_string()),
        description: Some("Relato reservado da cliente".to_string()),
    })
    .await
}

#[laravel::test]
async fn returns_only_what_identifies_the_contact(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let contact = seed_contact(firm.id, "Marina Prado", "client").await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({ "query": "marina" })).await?;
    let found = json!({
        "found": 1,
        "contacts": [{
            "source_ref": format!("contato:{}", contact.id),
            "id": contact.id,
            "name": "Marina Prado",
            "type": "client",
            "status": "new",
        }],
    });
    assert_eq!(output.result, found);
    assert_eq!(output.citations[0].href, format!("/erp/crm/contacts/{}", contact.id));
    assert_not_disclosed(&output, &[EMAIL, PHONE, "987654321", "Relato reservado"]);
    assert_eq!(output.touched_sources, [("contact".to_string(), contact.id, None)]);
    Ok(())
}

/// The contacts page searches them too; here a match would confirm whose address or number it is.
#[laravel::test]
async fn an_email_or_a_phone_finds_nobody(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    seed_contact(firm.id, "Marina Prado", "client").await?;
    let desk = Desk::open(&firm, &admin).await?;
    for query in [EMAIL, "example.test", PHONE, "987654321"] {
        let output = desk.expect("ok", TOOL, json!({ "query": query })).await?;
        assert_eq!(output.result["found"], 0, "{query}");
    }
    Ok(())
}

#[laravel::test]
async fn other_firms_and_erased_contacts_are_never_found(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let other_firm = create!(Firm::factory() {}).await?;
    seed_contact(other_firm.id, "Marina Vizinha", "lead").await?;
    create!(Contact::factory() {
        firm_id: firm.id,
        name: "Marina Eliminada".to_string(),
        anonymized_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({ "query": "marina" })).await?;
    assert_eq!(output.result, json!({ "found": 0, "contacts": [] }));
    Ok(())
}

#[laravel::test]
async fn arguments_and_permission_are_checked(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    for number in 1..=11 {
        let contact_type = if number == 11 { "client" } else { "lead" };
        seed_contact(firm.id, &format!("Família Quintana {number}"), contact_type).await?;
    }
    let desk = Desk::open(&firm, &admin).await?;

    for (arguments, found) in [
        (json!({ "query": "Quintana" }), 10),
        (json!({ "query": "Quintana", "limit": 50 }), 10),
        (json!({ "query": "Quintana", "limit": 2 }), 2),
        (json!({ "query": "Quintana", "type": "client" }), 1),
    ] {
        let output = desk.expect("ok", TOOL, arguments.clone()).await?;
        assert_eq!(output.result["found"], found, "{arguments}");
    }
    for arguments in [
        json!({}),
        json!({ "query": "" }),
        json!({ "query": "Ana", "type": "parte" }),
    ] {
        desk.expect("error", TOOL, arguments).await?;
    }

    let outsider = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    desk.expect("denied", TOOL, json!({ "query": "Quintana" })).await?;
    Ok(())
}
