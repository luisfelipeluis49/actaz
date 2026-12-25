//! The client's address and personal-use answer, which only some cities ask for (#439).

use app::models::Contact;
use app::services::contact_merge;
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::nfse::{self, ClientDetails};
use app::services::payments;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use crate::common::finance;

use super::lifecycle_and_http::{NfseFixture, TAKER_CNPJ, current_confirmation, seeded_firm_and_admin};
use super::recheck_high::create_non_admin_member;
use super::sao_paulo_city::{city_client, client_address};
use super::sao_paulo_flow::{city_firm, client_of};

fn details_url(fx: &NfseFixture) -> String {
    format!("/erp/financeiro/faturamento/{}/nfse/tomador-dados", fx.invoice_id)
}

fn address_body(changes: Value) -> Value {
    let mut body = json!({
        "personal_use": "nao", "address_street": "Rua Inventada", "address_number": "100",
        "address_complement": "Sala 5", "address_district": "Bela Vista", "address_city_ibge": "3550308",
        "address_state": "sp", "address_postal_code": "01310-000"
    });
    let fields = body.as_object_mut().expect("object");
    fields.extend(changes.as_object().expect("object").clone());
    body
}

async fn forget_details(fx: &NfseFixture) -> laravel::Result<()> {
    db::query!(
        "UPDATE finance_contact_documents SET address_encrypted = NULL, personal_use = NULL WHERE firm_id = {fx.firm.id}"
    )
    .update()
    .await?;
    Ok(())
}

#[laravel::test]
async fn the_preview_asks_for_client_data_until_it_is_complete(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let complete = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    forget_details(&fx).await?;
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    let issues = preview.blocking_issues.join("\n");
    assert!(
        issues.contains("uso ou consumo pessoal") && issues.contains("endereço do cliente"),
        "{issues}"
    );
    assert!(
        preview
            .client_details
            .is_some_and(|d| d.address.is_none() && d.personal_use.is_none())
    );
    assert_ne!(
        current_confirmation(fx.firm.id, fx.invoice_id).await?.taker_digest,
        complete.taker_digest
    );

    app.post(details_url(&fx))
        .acting_as(&fx.admin)
        .json(address_body(json!({})))
        .await
        .assert_redirect();
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(preview.blocking_issues, Vec::<String>::new());
    let details = preview.client_details.expect("details");
    assert_eq!(
        (details.address, details.personal_use),
        (Some(client_address()), Some(false))
    );
    assert_eq!(
        current_confirmation(fx.firm.id, fx.invoice_id).await?.taker_digest,
        complete.taker_digest
    );
    Ok(())
}

#[laravel::test]
async fn client_data_is_checked_and_blank_fields_keep_it(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    for (field, value) in [
        ("personal_use", "talvez"),
        ("public_body_level", "5"),
        ("address_street", ""),
        ("address_number", ""),
        ("address_district", ""),
        ("address_city_ibge", "3304557"),
        ("address_state", "XX"),
        ("address_postal_code", "123"),
    ] {
        app.post(details_url(&fx))
            .acting_as(&fx.admin)
            .json(address_body(json!({ field: value })))
            .await
            .assert_invalid(&[field]);
    }
    // Blank fields keep what is stored, and saving the CNPJ again does not erase the address.
    app.post(details_url(&fx))
        .acting_as(&fx.admin)
        .json(json!({ "personal_use": "sim" }))
        .await
        .assert_redirect();
    let contact_id = client_of(&fx).await?;
    let member_id = finance::member_id(fx.firm.id, fx.admin.id).await?;
    payments::save_payer_document(fx.firm.id, contact_id, "cnpj", TAKER_CNPJ, member_id, fx.admin.id).await?;
    let kept = nfse::export_client_details(fx.firm.id, contact_id)
        .await?
        .expect("details");
    assert_eq!((kept.address, kept.personal_use), (Some(client_address()), Some(true)));
    Ok(())
}

#[laravel::test]
async fn client_data_is_only_for_finance_managers_of_the_firm(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let (_, stranger) = seeded_firm_and_admin().await?;
    let colleague = create_non_admin_member(fx.firm.id).await?;
    for (user, status) in [(&stranger, 404), (&colleague, 403)] {
        app.post(details_url(&fx))
            .acting_as(user)
            .json(address_body(json!({})))
            .await
            .assert_status(status);
    }
    Ok(())
}

async fn new_client(fx: &NfseFixture, name: &str, cnpj: Option<&str>) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() {
        firm_id: fx.firm.id,
        contact_type: "client",
        status: "active",
        name: name.to_owned(),
    })
    .await?;
    if let Some(cnpj) = cnpj {
        let member_id = finance::member_id(fx.firm.id, fx.admin.id).await?;
        payments::save_payer_document(fx.firm.id, contact.id, "cnpj", cnpj, member_id, fx.admin.id).await?;
    }
    Ok(contact.id)
}

#[laravel::test]
async fn client_data_is_encrypted_and_exported(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let client_id = client_of(&fx).await?;
    let stored = db::query!("SELECT address_encrypted FROM finance_contact_documents WHERE contact_id = {client_id}")
        .scalar::<String>()
        .await?
        .expect("address");
    assert!(!stored.contains("Inventada"));
    let package = build_contact_export_package(fx.firm.id, client_id).await?;
    let exported = package.nfse_client_details.expect("exported details");
    assert_eq!(exported.address, Some(client_address()));
    Ok(())
}

/// The address and the answers `target` has after a contact with `TAKER_CNPJ`, that address and a city as public body
/// was merged into it. The target already answered the personal use when it has a number.
async fn after_merge(fx: &NfseFixture, target_cnpj: Option<&str>) -> laravel::Result<Option<ClientDetails>> {
    let source = new_client(fx, "Origem", Some(TAKER_CNPJ)).await?;
    let target = new_client(fx, "Destino", target_cnpj).await?;
    let answers = ClientDetails {
        public_body_level: Some("4".to_owned()),
        ..city_client()
    };
    nfse::save_client_details(fx.firm.id, source, fx.admin.id, answers).await?;
    if target_cnpj.is_some() {
        let own = ClientDetails {
            personal_use: Some(true),
            ..ClientDetails::default()
        };
        nfse::save_client_details(fx.firm.id, target, fx.admin.id, own).await?;
    }
    contact_merge::merge(&fx.admin, fx.firm.id, source, target).await?;
    let left = db::query!("SELECT count(*) FROM finance_contact_documents WHERE contact_id = {source}")
        .scalar::<i64>()
        .await?;
    assert_eq!(left, Some(0));
    nfse::export_client_details(fx.firm.id, target).await
}

#[laravel::test]
async fn in_a_merge_the_answers_follow_their_cnpj(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let moved = |personal_use: bool| ClientDetails {
        address: Some(client_address()),
        personal_use: Some(personal_use),
        public_body_level: Some("4".to_owned()),
        ..ClientDetails::default()
    };
    assert_eq!(after_merge(&fx, None).await?, Some(moved(false)));
    // The same number: only the empty answers are filled, and the target keeps its own one.
    assert_eq!(after_merge(&fx, Some(TAKER_CNPJ)).await?, Some(moved(true)));
    let own = ClientDetails {
        personal_use: Some(true),
        ..ClientDetails::default()
    };
    assert_eq!(after_merge(&fx, Some("12ABC34501DE35")).await?, Some(own));
    Ok(())
}
