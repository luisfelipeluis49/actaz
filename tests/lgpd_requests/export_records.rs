//! The export has what is kept about the person beside the CRM and case records (LGPD Art. 18).

use app::models::Contact;
use app::services::lgpd_requests::export::{build_contact_export_package, render_readable_summary};
use app::services::{lgpd_requests, nfse, payments};
use laravel::crypt;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::common::finance::member_id;

use super::{LgpdFixture, setup_fixture};

const CPF: &str = "52998224725";

/// A contact taken in by the staff, which also opens the three reminders to contact them.
async fn intake(app: &Application, f: &LgpdFixture) -> laravel::Result<i64> {
    app.post("/erp/crm/contacts")
        .acting_as(&f.admin_a)
        .form([("name", "Titular dos Registros")])
        .await
        .assert_redirect_to("/erp/crm/contacts");
    let contact = Contact::query()
        .filter(Contact::firm_id.eq(f.firm_a.id) & Contact::name.eq("Titular dos Registros"))
        .first_or_fail()
        .await?;
    Ok(contact.id)
}

async fn keep_records(f: &LgpdFixture, contact_id: i64) -> laravel::Result<()> {
    let member = member_id(f.firm_a.id, f.admin_a.id).await?;
    payments::save_payer_document(f.firm_a.id, contact_id, "cpf", CPF, member, f.admin_a.id).await?;
    let bank = crypt::encrypt_string("chave-pix@exemplo.com.br")?;
    db::query!(
        "INSERT INTO client_fund_bank_details (firm_id, contact_id, details_encrypted)
         VALUES ({f.firm_a.id}, {contact_id}, {bank})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn exported(firm_id: i64, contact_id: i64) -> laravel::Result<(Value, String)> {
    let package = build_contact_export_package(firm_id, contact_id).await?;
    Ok((serde_json::to_value(&package)?, render_readable_summary(&package)))
}

#[laravel::test]
async fn export_has_the_cpf_bank_details_reminders_and_requests(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact_id = intake(&app, &f).await?;
    keep_records(&f, contact_id).await?;
    lgpd_requests::create_portal_request(f.firm_a.id, contact_id, "acesso").await?;

    let (package, text) = exported(f.firm_a.id, contact_id).await?;
    assert_eq!(package["payer_document"], json!({"kind":"cpf","number":CPF}));
    assert_eq!(package["bank_details"], "chave-pix@exemplo.com.br");
    assert_eq!(package["follow_ups"].as_array().map(Vec::len), Some(3));
    assert_eq!(package["rights_requests"][0]["request_type"], "acesso");
    assert_eq!(package["nfse_client_details"], Value::Null);
    for line in [
        &format!("CPF: {CPF}"),
        "DADOS BANCÁRIOS PARA REPASSE: chave-pix@exemplo.com.br",
        "LEMBRETES DE CONTATO: 3",
        "acesso aos dados",
    ] {
        assert!(text.contains(line), "{line}");
    }

    let other_firm = db::query!("SELECT id FROM firms WHERE slug = 'escritorio-b'")
        .scalar::<i64>()
        .await?
        .expect("second firm");
    let (foreign, _) = exported(other_firm, contact_id).await?;
    for key in ["contact", "payer_document", "bank_details"] {
        assert_eq!(foreign[key], Value::Null, "{key}");
    }
    assert_eq!(
        (&foreign["follow_ups"], &foreign["rights_requests"]),
        (&json!([]), &json!([]))
    );
    Ok(())
}

#[laravel::test]
async fn the_readable_export_has_the_answers_for_the_tax_note(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact_id = intake(&app, &f).await?;
    keep_records(&f, contact_id).await?;
    let mut details = nfse::ClientDetails {
        personal_use: Some(true),
        ..Default::default()
    };
    details.set_payer(Some("4"), Some(false))?;
    nfse::save_client_details(f.firm_a.id, contact_id, f.admin_a.id, details).await?;

    let (_, text) = exported(f.firm_a.id, contact_id).await?;
    for line in [
        "Serviço para uso pessoal: sim",
        "Órgão público: sim, municipal",
        "Convênio com a União para reter a CSLL: não",
    ] {
        assert!(text.contains(line), "{line}");
    }
    Ok(())
}

/// A number with wrong check digits is kept until a person looks at it (ADR 0096), so the person gets it too.
#[laravel::test]
async fn export_has_a_number_under_review(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact_id = intake(&app, &f).await?;
    let old = crypt::encrypt_string("12345678901")?;
    db::query!("UPDATE contacts SET tax_document_encrypted = {old} WHERE id = {contact_id}")
        .update()
        .await?;
    let (package, text) = exported(f.firm_a.id, contact_id).await?;
    assert_eq!(package["document_to_review"], "12345678901");
    assert_eq!(package["payer_document"], Value::Null);
    assert!(text.contains("12345678901"), "{text}");
    Ok(())
}
