//! What the copy a data subject gets says and hides: every value is readable, records under restricted access are
//! announced to the person and counted for the member who approves it (#519).

use app::models::{Contact, LegalCase};
use app::services::lgpd_requests::{self, export};
use app::services::{nfse, payments};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::Value;

use crate::common::finance::member_id;

use super::exports::{insert_obligations, seed_interaction_and_whatsapp, seed_visibility_cases};
use super::{LgpdFixture, find_zip_entry, setup_fixture};

async fn seed_contact(f: &LgpdFixture) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Rosa Cópia",
        email: Some("rosa@exemplo.com.br".to_string()),
        contact_type: "client",
        subject: Some("Assunto do atendimento".to_string()),
        description: Some("Descrição informada no primeiro contato".to_string()),
    })
    .await
}

/// The CPF, the bank details and the billing address, all kept encrypted.
async fn seed_billing_records(f: &LgpdFixture, contact_id: i64) -> laravel::Result<()> {
    let member = member_id(f.firm_a.id, f.admin_a.id).await?;
    payments::save_payer_document(f.firm_a.id, contact_id, "cpf", "52998224725", member, f.admin_a.id).await?;
    // Written by hand: the screen asks for them only when there is a balance to pay back.
    let bank = crypt::encrypt_string("chave-pix@exemplo.com.br")?;
    db::query!(
        "INSERT INTO client_fund_bank_details (firm_id, contact_id, details_encrypted)
         VALUES ({f.firm_a.id}, {contact_id}, {bank})"
    )
    .insert()
    .await?;
    let details = nfse::ClientDetails {
        address: Some(nfse::ClientAddress {
            street: "Avenida Paulista".to_string(),
            number: "100".to_string(),
            complement: String::new(),
            district: "Bela Vista".to_string(),
            city_ibge: "3550308".to_string(),
            state: "SP".to_string(),
            postal_code: "01310100".to_string(),
        }),
        ..Default::default()
    };
    nfse::save_client_details(f.firm_a.id, contact_id, f.admin_a.id, details).await
}

async fn insert_requirement(f: &LgpdFixture, contact_id: i64, case_id: i64, label: &str) -> laravel::Result<()> {
    let label = crypt::encrypt_string(label)?;
    let instruction = crypt::encrypt_string("Envie frente e verso")?;
    let message = crypt::encrypt_string("Segue o documento pedido")?;
    db::query!(
        "INSERT INTO document_requirements
            (firm_id, legal_case_id, contact_id, label_encrypted, expected_kind, status,
             portal_instruction_encrypted, portal_client_message_encrypted)
         VALUES ({f.firm_a.id}, {case_id}, {contact_id}, {label}, 'outro', 'pendente', {instruction}, {message})"
    )
    .insert()
    .await?;
    Ok(())
}

/// One monitor on the case with one movement.
async fn insert_movement(f: &LgpdFixture, case_id: i64) -> laravel::Result<()> {
    let cnj = crypt::encrypt_string("0000001-00.2026.8.26.0100")?;
    let monitor = db::query!(
        "INSERT INTO process_monitors (firm_id, legal_case_id, cnj_number_encrypted, tribunal, provider)
         VALUES ({f.firm_a.id}, {case_id}, {cnj}, 'TJSP', 'fake') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("monitor");
    let description = crypt::encrypt_string("Juntada de petição")?;
    let source_id = format!("movement-{case_id}");
    let sha256 = "a".repeat(64);
    db::query!(
        "INSERT INTO process_movements
            (firm_id, monitor_id, source, source_movement_id, occurred_at, description_encrypted, raw_sha256)
         VALUES ({f.firm_a.id}, {monitor}, 'fake', {source_id}, now(), {description}, {sha256})"
    )
    .insert()
    .await?;
    Ok(())
}

async fn insert_explanation(f: &LgpdFixture, contact_id: i64, case_id: i64) -> laravel::Result<()> {
    let text = crypt::encrypt_string("A sentença foi publicada.")?;
    db::query!(
        "INSERT INTO case_act_explanations
            (firm_id, legal_case_id, contact_id, source_kind, source_id, act_kind,
             structured_facts_json_encrypted, draft_text_encrypted, approved_text_encrypted, status)
         VALUES ({f.firm_a.id}, {case_id}, {contact_id}, 'publication', {case_id}, 'sentenca',
                 {text}, {text}, {text}, 'approved')"
    )
    .insert()
    .await?;
    Ok(())
}

async fn insert_noted_obligation(f: &LgpdFixture, contact_id: i64) -> laravel::Result<()> {
    let title = crypt::encrypt_string("Renovar procuração")?;
    let notes = crypt::encrypt_string("Pedir nova assinatura")?;
    db::query!(
        "INSERT INTO document_obligations
            (firm_id, kind, title_encrypted, notes_encrypted, contact_id, due_on, series_start_on)
         VALUES ({f.firm_a.id}, 'validade_procuracao', {title}, {notes}, {contact_id}, '2027-02-10', '2027-02-10')"
    )
    .insert()
    .await?;
    Ok(())
}

/// The two files of the ZIP the person downloads.
async fn zip_of_the_copy(f: &LgpdFixture, contact_id: i64) -> laravel::Result<(Value, String)> {
    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact_id, "portabilidade").await?;
    let _queue = queue::fake();
    let req = lgpd_requests::enqueue_export(f.firm_a.id, req.id, f.admin_a.id, req.revision).await?;
    Box::pin(export::process_export_job(f.firm_a.id, req.id)).await?;
    let zip = lgpd_requests::download_export(f.firm_a.id, req.id, "staff", Some(f.admin_a.id)).await?;
    let json = find_zip_entry(&zip, "dados-titular.json").expect("dados-titular.json");
    let summary = find_zip_entry(&zip, "resumo-titular.txt").expect("resumo-titular.txt");
    Ok((serde_json::from_str(&json).expect("json"), summary))
}

fn strings<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => found.push(text),
        Value::Array(items) => items.iter().for_each(|item| strings(item, found)),
        Value::Object(fields) => fields.values().for_each(|field| strings(field, found)),
        _ => {}
    }
}

/// Every value that `APP_KEY` can still open: it went out without being decrypted.
fn ciphertext_in<'a>(json: &'a Value, summary: &'a str) -> Vec<&'a str> {
    let mut values = Vec::new();
    strings(json, &mut values);
    values.extend(summary.split_whitespace());
    values.retain(|value| crypt::decrypt_string(value).is_ok());
    values
}

#[laravel::test]
async fn every_value_of_the_copy_is_readable(_: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = seed_contact(&f).await?;
    let case = create!(LegalCase::factory() { firm_id: f.firm_a.id, contact_id: Some(contact.id) }).await?;
    seed_interaction_and_whatsapp(&f, &contact).await?;
    seed_billing_records(&f, contact.id).await?;
    insert_requirement(&f, contact.id, case.id, "Documento de identidade").await?;
    insert_movement(&f, case.id).await?;
    insert_explanation(&f, contact.id, case.id).await?;
    insert_noted_obligation(&f, contact.id).await?;

    let (json, summary) = zip_of_the_copy(&f, contact.id).await?;

    assert_eq!(ciphertext_in(&json, &summary), Vec::<&str>::new());
    // Each source that is kept encrypted is in the copy, so the check above looked at it.
    for pointer in [
        "/contact/subject",
        "/contact/description",
        "/interactions/0/summary",
        "/whatsapp/0/phone",
        "/whatsapp/0/messages/0/body",
        "/document_requirements/0/label",
        "/document_requirements/0/portal_instruction",
        "/document_requirements/0/portal_client_message",
        "/obligations/0/title",
        "/obligations/0/notes",
        "/process_movements/0/description",
        "/case_act_explanations/0/explanation",
        "/payer_document/number",
        "/bank_details",
        "/nfse_client_details/address/street",
    ] {
        let value = json.pointer(pointer).and_then(Value::as_str);
        assert!(value.is_some_and(|value| !value.is_empty()), "{pointer}: {value:?}");
    }
    assert_eq!(json["contact"]["subject"], "Assunto do atendimento");
    Ok(())
}

/// A contact with a normal, a confidential and a sealed case, each with records.
async fn contact_with_restricted_records(f: &LgpdFixture) -> laravel::Result<Contact> {
    let contact = seed_contact(f).await?;
    let (normal, confidential, sealed) = seed_visibility_cases(f, &contact).await?;
    insert_obligations(f, &contact, &normal, &confidential, &sealed).await?;
    insert_movement(f, confidential.id).await?;
    insert_movement(f, sealed.id).await?;
    insert_requirement(f, contact.id, sealed.id, "Documento do caso em segredo").await?;
    Ok(contact)
}

#[laravel::test]
async fn the_copy_and_the_ready_answer_say_that_records_were_left_out(_: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = contact_with_restricted_records(&f).await?;
    let (json, summary) = zip_of_the_copy(&f, contact.id).await?;

    let notice = "Podem existir registros sob acesso restrito que não foram incluídos nesta cópia.";
    assert!(
        json["restricted_records_notice"]
            .as_str()
            .is_some_and(|text| text.starts_with(notice))
    );
    assert!(summary.contains(notice), "{summary}");
    let answer = lgpd_requests::default_response_template("acesso", "recebida", None);
    assert!(answer.contains(notice), "{answer}");
    let text = json.to_string();
    for hidden in [
        "Caso Confidencial Oculto",
        "Caso Sigiloso Oculto",
        "Documento do caso em segredo",
    ] {
        assert!(!text.contains(hidden) && !summary.contains(hidden), "{hidden}");
    }
    Ok(())
}

fn page_props(body: &str) -> Value {
    let marker = "<script data-page=\"app\" type=\"application/json\">";
    let start = body.find(marker).expect("data-page script") + marker.len();
    let end = start + body[start..].find("</script>").expect("end of data-page script");
    serde_json::from_str::<Value>(&body[start..end]).expect("page json")["props"].take()
}

#[laravel::test]
async fn the_approver_sees_how_many_confidential_records_were_left_out(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = contact_with_restricted_records(&f).await?;
    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "acesso").await?;

    let page = app.get(format!("/adm/lgpd/{}", req.id)).acting_as(&f.admin_a).await;
    page.assert_ok();
    let counts: Vec<(String, i64)> = page_props(&page.text())["restricted_records"]
        .as_array()
        .expect("counts")
        .iter()
        .map(|entry| {
            (
                entry["kind"].as_str().unwrap_or_default().to_string(),
                entry["count"].as_i64().unwrap_or(0),
            )
        })
        .collect();

    // The sealed case has one of each too, and none of them is counted.
    let expected = [("cases", 1), ("obligations", 1), ("process_movements", 1)];
    assert_eq!(counts, expected.map(|(kind, count)| (kind.to_string(), count)));
    Ok(())
}
