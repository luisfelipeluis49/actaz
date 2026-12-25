//! Faults that do not stop the rotation, or stop it late.

use app::models::legal_case::CaseText;
use app::models::{Contact, LegalCase, WhatsappThread};
use app::services::whatsapp::webhook::{normalize_whatsapp_phone, phone_hash_for_firm};
use laravel::crypt::Encrypted;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{app_with_previous_key, lost, member, previous};

const PHONE: &str = "5511999998888";
const OLD_HASH: &str = "computed-with-the-old-key";

/// The thread from before the change of the key, with an unreadable phone at first.
async fn old_thread(firm_id: i64, phone: &str) -> laravel::Result<i64> {
    let thread = create!(WhatsappThread {
        firm_id: firm_id,
        phone_hash: OLD_HASH.to_string(),
        phone_encrypted: PHONE.to_string(),
    })
    .await?;
    let name = previous("Cliente do WhatsApp")?;
    db::query!(
        "UPDATE whatsapp_threads SET phone_encrypted = {phone}, contact_name_encrypted = {name} WHERE id = {thread.id}"
    )
    .update()
    .await?;
    Ok(thread.id)
}

async fn contact_with_subject(firm_id: i64, subject: &str) -> laravel::Result<i64> {
    let contact = create!(Contact::factory() { firm_id: firm_id }).await?;
    db::query!("UPDATE contacts SET subject = {subject} WHERE id = {contact.id}")
        .update()
        .await?;
    Ok(contact.id)
}

/// The same person wrote again after a run that could not read the phone. Then the key turns up.
async fn two_threads_of_one_person(app: &Application, firm_id: i64) -> laravel::Result<i64> {
    let thread_id = old_thread(firm_id, &lost()?).await?;
    app.command("sealed:rotate-keys").await.assert_exit_code(1);
    create!(WhatsappThread {
        firm_id: firm_id,
        phone_hash: phone_hash_for_firm(firm_id, &normalize_whatsapp_phone(PHONE))?,
        phone_encrypted: PHONE.to_string(),
    })
    .await?;
    let phone = previous(PHONE)?;
    db::query!("UPDATE whatsapp_threads SET phone_encrypted = {phone} WHERE id = {thread_id}")
        .update()
        .await?;
    Ok(thread_id)
}

async fn incident(firm_id: i64) -> laravel::Result<i64> {
    let measures = previous("Senhas trocadas")?;
    let incident = db::query!(
        "INSERT INTO security_incidents (firm_id, title, incident_type, detected_at, systems_affected,
             data_categories_affected, severity, containment_measures_encrypted)
         VALUES ({firm_id}, 'Teste', 'outro', now(), 'ERP', 'Nenhuma', 'baixo', {measures}) RETURNING id"
    );
    Ok(incident.scalar::<i64>().await?.expect("incident"))
}

#[laravel::test(app = app_with_previous_key)]
async fn a_second_thread_with_the_same_number_does_not_stop_the_later_stages(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let thread_id = two_threads_of_one_person(&app, firm_id).await?;
    // This table comes after WhatsApp.
    let incident = incident(firm_id).await?;

    for _ in 0..2 {
        let run = app.command("sealed:rotate-keys").await;
        run.assert_exit_code(1);
        run.assert_output_contains(&format!(
            "whatsapp_threads: 1 recriptografados, mas com índice que outro registro já tem, registros {thread_id}"
        ));
        run.assert_output_missing(PHONE);
    }

    let (hash, phone) = db::query!("SELECT phone_hash, phone_encrypted FROM whatsapp_threads WHERE id = {thread_id}")
        .select_one_as::<(String, Encrypted<String>)>()
        .await?
        .expect("thread");
    assert_eq!((hash.as_str(), phone.as_str()), (OLD_HASH, PHONE));
    assert!(!phone.uses_previous_key(), "the phone itself is under the new key");
    let later = db::query!("SELECT containment_measures_encrypted FROM security_incidents WHERE id = {incident}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("incident");
    assert!(!later.uses_previous_key(), "the later stage ran");
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn the_list_is_printed_also_when_a_later_stage_fails(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let contact_id = contact_with_subject(firm_id, &lost()?).await?;
    db::query!("ALTER TABLE deadline_changes RENAME TO deadline_changes_gone")
        .statement()
        .await?;

    let run = app.command("sealed:rotate-keys").await;

    run.assert_failed();
    run.assert_output_contains(&format!("contacts: 1 ilegíveis, registros {contact_id}"));
    run.assert_error_output_contains("Mantenha a chave antiga");
    let recorded = db::query!("SELECT count(*) FROM firm_security_policies WHERE last_key_rotation_at IS NOT NULL")
        .scalar::<i64>()
        .await?;
    assert_eq!(recorded, Some(0), "a rotation that broke off is not recorded as one");
    Ok(())
}

/// It opens, so it goes under the new key; without a known form there is no number for the index.
#[laravel::test(app = app_with_previous_key)]
async fn a_case_text_without_a_known_form_is_encrypted_again(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let mut legal_case = create!(LegalCase::factory() { firm_id: firm_id }).await?;
    let text = CaseText {
        title: "Caso em sigilo".to_string(),
        case_number: Some("0000001-45.2024.8.26.0100".to_string()),
        ..CaseText::default()
    };
    legal_case.write_text(text, true).await?;
    let odd = previous("sem forma conhecida")?;
    db::query!("UPDATE legal_cases SET sealed_text = {odd}, case_number_index = {OLD_HASH} WHERE id = {legal_case.id}")
        .update()
        .await?;

    let run = app.command("sealed:rotate-keys").await;

    run.assert_exit_code(1);
    run.assert_output_contains(&format!(
        "legal_cases: 1 recriptografados, mas sem formato conhecido para recalcular o índice, registros {}",
        legal_case.id
    ));
    let (text, index) = db::query!("SELECT sealed_text, case_number_index FROM legal_cases WHERE id = {legal_case.id}")
        .select_one_as::<(Encrypted<String>, String)>()
        .await?
        .expect("case");
    assert_eq!((text.as_str(), index.as_str()), ("sem forma conhecida", OLD_HASH));
    assert!(!text.uses_previous_key());
    Ok(())
}
