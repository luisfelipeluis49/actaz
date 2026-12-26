//! `sealed:rotate-keys` goes on after a stored value that no key opens, leaves it as it is and reports it (#519).

use crate::common::encrypted::plain;
use app::models::legal_case::CaseText;
use app::models::{Contact, Deadline, Firm, FirmUser, LegalCase, Publication, WhatsappThread};
use app::services::vault::{self, NewDocument};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const PREVIOUS_KEY: &str = "test-only-old-key-for-unreadable";
const LOST_KEY: &str = "test-only-key-that-nobody-has-!!";
const LOST_TEXT: &str = "52998224725";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

fn previous(text: &str) -> laravel::Result<String> {
    Ok(Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?.encrypt_string(text)?)
}

fn lost() -> laravel::Result<String> {
    Ok(Encrypter::new(LOST_KEY, Cipher::Aes256Cbc)?.encrypt_string(LOST_TEXT)?)
}

async fn member() -> laravel::Result<FirmUser> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id))
        .first_or_fail()
        .await
}

/// Both runs end with exit code 1 and say the same, with IDs and without the content.
async fn run_twice(app: &Application, expected: &[String]) {
    for _ in 0..2 {
        let run = app.command("sealed:rotate-keys").await;
        run.assert_exit_code(1);
        for line in expected {
            run.assert_output_contains(line);
        }
        run.assert_output_missing(LOST_TEXT);
        run.assert_error_output_missing(LOST_TEXT);
        run.assert_error_output_contains("ficaram como estavam");
    }
}

fn assert_current(stored: &Encrypted<String>, text: &str) {
    assert_eq!(stored.as_str(), text);
    assert!(!stored.uses_previous_key(), "{text} is still under the previous key");
}

/// The texts of the payer: the two lost ones as they were, and the two readable ones under the current key.
async fn assert_only_the_lost_texts_stay(payer: &Contact, lost: &str) -> laravel::Result<()> {
    let (document, address, subject, description) = db::query!(
        "SELECT d.document_encrypted, d.address_encrypted, c.subject, c.description
         FROM finance_contact_documents d JOIN contacts c ON c.firm_id = d.firm_id AND c.id = d.contact_id
         WHERE d.firm_id = {payer.firm_id} AND d.contact_id = {payer.id}"
    )
    .select_one_as::<(String, Encrypted<String>, String, Encrypted<String>)>()
    .await?
    .expect("payer");
    assert_eq!((document.as_str(), subject.as_str()), (lost, lost));
    assert_current(&address, "Rua Inventada, 1");
    assert_current(&description, "Relato do caso");
    Ok(())
}

/// A payer whose CPF cannot be read, with an address and a contact text under the previous key.
async fn payer_with_lost_document(member: &FirmUser, document: &str) -> laravel::Result<Contact> {
    let firm_id = member.firm_id;
    let contact = create!(Contact::factory() { firm_id: firm_id }).await?;
    let address = previous("Rua Inventada, 1")?;
    db::query!(
        "INSERT INTO finance_contact_documents
             (firm_id, contact_id, document_kind, document_encrypted, address_encrypted, updated_by)
         VALUES ({firm_id}, {contact.id}, 'cpf', {document}, {address}, {member.id})"
    )
    .insert()
    .await?;
    let description = previous("Relato do caso")?;
    db::query!(
        "UPDATE contacts SET subject = {document}, description = {description}
         WHERE firm_id = {firm_id} AND id = {contact.id}"
    )
    .update()
    .await?;
    Ok(contact)
}

#[laravel::test(app = app_with_previous_key)]
async fn one_lost_cpf_does_not_stop_the_other_columns_rows_and_tables(app: Application) -> laravel::Result<()> {
    let member = member().await?;
    let firm_id = member.firm_id;
    let lost = lost()?;
    let payer = payer_with_lost_document(&member, &lost).await?;
    let later = create!(Contact::factory() { firm_id: firm_id }).await?;
    let subject = previous("Assunto do outro contato")?;
    db::query!("UPDATE contacts SET subject = {subject} WHERE firm_id = {firm_id} AND id = {later.id}")
        .update()
        .await?;
    let note = previous("Processo fiscal em aberto")?;
    db::query!(
        "UPDATE firms SET finance_tax_proceeding_open = true, finance_tax_proceeding_note_encrypted = {note}
         WHERE id = {firm_id}"
    )
    .update()
    .await?;

    let expected = [
        format!("finance_contact_documents: 1 ilegíveis, registros {}", payer.id),
        format!("contacts: 1 ilegíveis, registros {}", payer.id),
    ];
    run_twice(&app, &expected).await;

    assert_only_the_lost_texts_stay(&payer, &lost).await?;
    let later = Contact::find_or_fail(later.id).await?;
    assert_eq!(later.read_subject(), Ok(Some("Assunto do outro contato")));
    assert!(!later.subject.uses_previous_key());
    let note = db::query!("SELECT finance_tax_proceeding_note_encrypted FROM firms WHERE id = {firm_id}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("note");
    assert_current(&note, "Processo fiscal em aberto");
    Ok(())
}

async fn sealed_case(firm_id: i64) -> laravel::Result<LegalCase> {
    let mut legal_case = create!(LegalCase::factory() { firm_id: firm_id }).await?;
    let text = CaseText {
        title: "Caso em sigilo".to_string(),
        case_number: Some("0000001-45.2024.8.26.0100".to_string()),
        ..CaseText::default()
    };
    legal_case.write_text(text, true).await?;
    Ok(legal_case)
}

const OLD_INDEX: &str = "computed-with-the-old-key";

/// The case row and the thread as they are stored: text, computed value.
async fn stored(sql: &'static str, id: i64) -> laravel::Result<(String, String)> {
    let row = db::transaction(async |tx| tx.query(sql).bind(id).select_one_as::<(String, String)>().await).await?;
    Ok(row.expect("row"))
}

/// Values computed from a lost text cannot be computed again, so they stay like the text itself.
#[laravel::test(app = app_with_previous_key)]
async fn the_index_and_the_hash_of_a_lost_text_stay(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let (lost, name) = (lost()?, previous("Cliente do WhatsApp")?);
    let case_id = sealed_case(firm_id).await?.id;
    let thread_id = create!(WhatsappThread {
        firm_id: firm_id,
        phone_hash: OLD_INDEX.to_string(),
        phone_encrypted: "5511999998888".to_string(),
    })
    .await?
    .id;
    db::query!("UPDATE legal_cases SET sealed_text = {lost}, case_number_index = {OLD_INDEX} WHERE id = {case_id}")
        .update()
        .await?;
    db::query!(
        "UPDATE whatsapp_threads SET phone_encrypted = {lost}, contact_name_encrypted = {name} WHERE id = {thread_id}"
    )
    .update()
    .await?;

    let expected = [
        format!("legal_cases: 1 ilegíveis, registros {case_id}"),
        format!("whatsapp_threads: 1 ilegíveis, registros {thread_id}"),
    ];
    run_twice(&app, &expected).await;

    let kept = (lost, OLD_INDEX.to_string());
    let case_sql = "SELECT sealed_text, case_number_index FROM legal_cases WHERE id = $1";
    assert_eq!(stored(case_sql, case_id).await?, kept);
    let thread_sql = "SELECT phone_encrypted, phone_hash FROM whatsapp_threads WHERE id = $1";
    assert_eq!(stored(thread_sql, thread_id).await?, kept);
    let thread = db::query!("SELECT contact_name_encrypted FROM whatsapp_threads WHERE id = {thread_id}");
    let name = thread.scalar::<Encrypted<String>>().await?.expect("name");
    assert_current(&name, "Cliente do WhatsApp");
    Ok(())
}

/// The opposing parties of a conflict record are a JSON list: one lost document leaves the rest of the list to rotate.
#[laravel::test(app = app_with_previous_key)]
async fn one_lost_document_in_a_list_leaves_the_other_parties(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let lost = lost()?;
    let parties = json!([
        { "name_key": "parte perdida", "document": &lost, "document_index": "lost-index" },
        { "name_key": "parte legivel", "document": previous("12345678000195")?, "document_index": "old-index" },
    ]);
    let (subject, names) = (previous("Antigo titular")?, previous("[\"Partes\"]")?);
    let id = db::query!(
        "INSERT INTO crm_conflict_records
             (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on)
         VALUES ({firm_id}, {subject}, {parties}, {names}, '2027-03-15', '2027-09-15', '2032-09-15')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("record");

    run_twice(&app, &[format!("crm_conflict_records: 1 ilegíveis, registros {id}")]).await;

    let (subject, parties) = db::query!(
        "SELECT subject_name, opposing_parties FROM crm_conflict_records WHERE firm_id = {firm_id} AND id = {id}"
    )
    .select_one_as::<(Encrypted<String>, serde_json::Value)>()
    .await?
    .expect("record");
    assert_current(&subject, "Antigo titular");
    assert_eq!(parties[0]["document"], json!(lost));
    assert_eq!(parties[0]["document_index"], "lost-index");
    assert_ne!(parties[1]["document_index"], "old-index");
    let current = Encrypter::new(
        laravel::crypt::Encrypter::from_config(&app.config().app)?.key(),
        Cipher::Aes256Cbc,
    )?;
    let rotated = parties[1]["document"].as_str().expect("document");
    assert_eq!(current.decrypt_string(rotated)?, "12345678000195");
    Ok(())
}

/// Files are encrypted with their own key, and that key is wrapped with `APP_KEY`.
#[laravel::test(app = app_with_previous_key)]
async fn a_lost_file_key_is_reported_and_the_transcript_still_rotates(app: Application) -> laravel::Result<()> {
    let _disk = laravel::storage::fake(app::config::filesystems::VAULT_DISK)?;
    let firm_id = member().await?.firm_id;
    let new = NewDocument {
        title: "Documento",
        kind: "other",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: None,
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: false,
    };
    let document = vault::store_bytes(firm_id, new, b"%PDF-1.7\nx\n%%EOF".to_vec()).await?;
    let transcript = previous("Texto transcrito")?;
    db::query!(
        "UPDATE vault_documents SET data_key_encrypted = 'v1:bG9zdA==', transcript_encrypted = {transcript}
         WHERE firm_id = {firm_id} AND id = {document.id}"
    )
    .update()
    .await?;

    run_twice(
        &app,
        &[format!("vault_documents: 1 ilegíveis, registros {}", document.id)],
    )
    .await;

    let (data_key, transcript) = db::query!(
        "SELECT data_key_encrypted, transcript_encrypted FROM vault_documents
         WHERE firm_id = {firm_id} AND id = {document.id}"
    )
    .select_one_as::<(String, Encrypted<String>)>()
    .await?
    .expect("document");
    assert_eq!(data_key, "v1:bG9zdA==");
    assert_current(&transcript, "Texto transcrito");
    Ok(())
}

/// These texts are encrypted because their case is sealed, and rotate on their own.
#[laravel::test(app = app_with_previous_key)]
async fn the_publications_and_filing_proofs_of_sealed_cases_rotate(app: Application) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let legal_case = sealed_case(firm_id).await?;
    let publication = create!(Publication::factory() { firm_id: firm_id, legal_case_id: Some(legal_case.id) }).await?;
    let content =
        previous(&json!({ "raw_text": "Teor sigiloso", "raw_payload": {}, "case_number": null }).to_string())?;
    db::query!(
        "UPDATE publications SET sealed_content = {content} WHERE firm_id = {firm_id} AND id = {publication.id}"
    )
    .update()
    .await?;
    let deadline = create!(Deadline::factory() { firm_id: firm_id, legal_case_id: legal_case.id }).await?;
    let protocol = previous("2026.0001")?;
    let proof_id = db::query!(
        "INSERT INTO filing_proofs
             (firm_id, deadline_id, protocol_number, filed_at, disk, storage_path, size, mime, sha256, is_encrypted)
         VALUES ({firm_id}, {deadline.id}, {protocol}, now(), 'vault', 'x', 1, 'application/pdf', repeat('a', 64), true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("proof");

    // The file of the proof is not in the Vault yet, so the run is not complete (`key_rotation::losses`).
    app.command("sealed:rotate-keys").await.assert_exit_code(1);

    let sealed = Publication::find_or_fail(publication.id).await?.sealed_content;
    assert!(!sealed.uses_previous_key());
    assert_eq!(plain(&sealed).expect("sealed").raw_text, "Teor sigiloso");
    let protocol =
        db::query!("SELECT protocol_number FROM filing_proofs WHERE firm_id = {firm_id} AND id = {proof_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .expect("protocol");
    assert_current(&protocol, "2026.0001");
    Ok(())
}

/// The rotation writes no other column of the case, so it is no edit of it.
#[laravel::test(app = app_with_previous_key)]
async fn the_reason_of_a_lifted_secrecy_rotates_and_a_clean_run_ends_with_zero(
    app: Application,
) -> laravel::Result<()> {
    let firm_id = member().await?.firm_id;
    let legal_case = create!(LegalCase::factory() { firm_id: firm_id }).await?;
    let decision = previous("Decisao que levantou o sigilo")?;
    db::query!(
        "UPDATE legal_cases SET secrecy_lift_decision = {decision} WHERE firm_id = {firm_id} AND id = {legal_case.id}"
    )
    .update()
    .await?;
    let before = LegalCase::find_or_fail(legal_case.id).await?;

    app.command("sealed:rotate-keys").await.assert_exit_code(0);

    let after = LegalCase::find_or_fail(legal_case.id).await?;
    let decision = after.secrecy_lift_decision.read("legal_cases", after.id);
    assert_eq!(
        decision.unwrap().map(String::as_str),
        Some("Decisao que levantou o sigilo")
    );
    assert!(!after.secrecy_lift_decision.uses_previous_key());
    assert_eq!(
        after.updated_at, before.updated_at,
        "an open case form can still be saved"
    );
    Ok(())
}
