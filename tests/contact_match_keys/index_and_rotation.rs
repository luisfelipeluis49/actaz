use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::models::{Contact, Firm};
use app::services::channel_capture::{CaptureSender, MatchedBy, matching};
use app::services::client_documents::{self, ClientDocument, Writer};
use app::services::contact_match_keys;
use app::services::portal;
use app::support::blind_index::{ContactMatchKind, contact_match_index};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{deliver_whatsapp_and_load_thread, find_match_once, seed_portal_access};

const PREVIOUS_KEY: &str = "test-only-old-key-for-match-keys";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

async fn seed_stale_previous_key_contact(firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let old_doc = previous.encrypt_string("98765432100")?;
    db::transaction(async |tx| {
        tx.query("UPDATE contacts SET tax_document_encrypted = $1 WHERE firm_id = $2 AND id = $3")
            .bind(old_doc)
            .bind(firm_id)
            .bind(contact_id)
            .update()
            .await?;
        tx.query("UPDATE contact_match_keys SET key_index = repeat('0', 64) WHERE firm_id = $1 AND contact_id = $2")
            .bind(firm_id)
            .bind(contact_id)
            .update()
            .await?;
        Ok(())
    })
    .await
}

async fn explain_actual_rows(tx: &mut db::Transaction<'_>, firm_id: i64, index: &str) -> laravel::Result<i64> {
    let json_plan: serde_json::Value = tx
        .query(
            "EXPLAIN (ANALYZE, FORMAT JSON)
             SELECT contact_id FROM contact_match_keys
             WHERE firm_id = $1 AND kind = $2 AND key_index = $3",
        )
        .bind(firm_id)
        .bind(ContactMatchKind::Email.as_str())
        .bind(index)
        .scalar::<serde_json::Value>()
        .await?
        .expect("explain json");
    let actual = &json_plan[0]["Plan"]["Actual Rows"];
    Ok(actual
        .as_i64()
        .or_else(|| actual.as_f64().map(|rows| rows.round() as i64))
        .unwrap_or(-1))
}

#[laravel::test]
async fn explain_confirms_index_scan_on_contact_match_keys(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("explain-me@example.test".to_string()),
    })
    .await?;
    let index = contact_match_index(firm.id, ContactMatchKind::Email, "explain-me@example.test")?;

    let plan = db::transaction(async |tx| {
        tx.query("SET LOCAL enable_seqscan = off").statement().await?;
        let rows = tx
            .query(
                "EXPLAIN (FORMAT TEXT)
                 SELECT contact_id FROM contact_match_keys
                 WHERE firm_id = $1 AND kind = $2 AND key_index = $3",
            )
            .bind(firm.id)
            .bind(ContactMatchKind::Email.as_str())
            .bind(index)
            .select_as::<(String,)>()
            .await?;
        Ok(rows.into_iter().map(|(line,)| line).collect::<Vec<_>>().join("\n"))
    })
    .await?;

    // In a nearly empty table both indexes cost the same, so which one PostgreSQL takes is chance.
    let indexes = ["contact_match_keys_lookup_idx", "contact_match_keys_pkey"];
    assert!(indexes.iter().any(|name| plan.contains(name)), "{plan}");
    assert!(!plan.contains("Seq Scan"), "{plan}");
    let condition = plan.lines().find(|line| line.contains("Index Cond"));
    for column in ["firm_id", "kind", "key_index"] {
        assert!(condition.is_some_and(|line| line.contains(column)), "{column}: {plan}");
    }
    Ok(())
}

#[laravel::test]
async fn matching_under_lock_funnel_only_touches_hit_rows(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    for i in 0..25 {
        create!(Contact::factory() {
            firm_id: firm.id,
            email: Some(format!("noise-{i}@example.test")),
            phone: Some(format!("1198888{:04}", 1000 + i)),
        })
        .await?;
    }
    let target = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("needle@example.test".to_string()),
    })
    .await?;
    let index = contact_match_index(firm.id, ContactMatchKind::Email, "needle@example.test")?;

    let (actual_rows, outcome) = db::transaction(async |tx| {
        app::services::crm_funnel::lock_funnel(tx, firm.id).await?;
        tx.query("SET LOCAL enable_seqscan = off").statement().await?;
        let rows = explain_actual_rows(tx, firm.id, &index).await?;
        let sender = CaptureSender {
            email: Some("needle@example.test".into()),
            ..Default::default()
        };
        let matched = matching::find_matches(tx, firm.id, &sender, true).await?;
        Ok((rows, matched))
    })
    .await?;

    assert_eq!(actual_rows, 1);
    assert_eq!(
        outcome.map(|m| (m.primary_contact_id, m.matched_by)),
        Some((target.id, MatchedBy::Email))
    );
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_rotate_keys_recomputes_match_keys_for_all_three_lookups(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let firm = create!(Firm::factory() {}).await?;
    let contact = create!(Contact::factory() {
        firm_id: firm.id,
        email: Some("rotate-me@example.test".to_string()),
        phone: Some("11911112222".to_string()),
    })
    .await?;
    seed_portal_access(firm.id, contact.id).await?;
    seed_stale_previous_key_contact(firm.id, contact.id).await?;
    assert!(
        contact_match_keys::lookup_db(firm.id, ContactMatchKind::Email, "rotate-me@example.test")
            .await?
            .is_empty()
    );

    app.command("sealed:rotate-keys").await.assert_successful();

    let sender = CaptureSender {
        document: Some("987.654.321-00".into()),
        ..Default::default()
    };
    let cap = find_match_once(firm.id, &sender).await?;
    assert_eq!(
        cap.map(|m| (m.primary_contact_id, m.matched_by)),
        Some((contact.id, MatchedBy::Document))
    );

    portal::request_login(&firm, "rotate-me@example.test", "https://rot.test", None, None).await?;
    DeliverMailOutbox::default().handle().await?;
    mail.assert_sent::<OutboxPlainMail>();

    let thread = deliver_whatsapp_and_load_thread(firm.id, "pn-rot", "wamid.rot", "5511911112222").await?;
    assert_eq!(thread.contact_id, Some(contact.id));
    Ok(())
}

/// The change of the key keeps what it cannot compute again. An edit writes the keys of what the person saved.
#[laravel::test(app = app_with_previous_key)]
async fn the_key_of_a_lost_document_stays_in_the_rotation_and_goes_with_an_edit(
    app: Application,
) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let lost = Encrypter::new("test-only-key-that-nobody-has-!!", Cipher::Aes256Cbc)?.encrypt_string("52998224725")?;
    let old_index = "f".repeat(64);
    db::query!("UPDATE contacts SET tax_document_encrypted = {lost} WHERE id = {contact.id}")
        .update()
        .await?;
    db::query!(
        "INSERT INTO contact_match_keys (firm_id, contact_id, kind, key_index)
         VALUES ({firm.id}, {contact.id}, 'document', {old_index})"
    )
    .insert()
    .await?;

    app.command("sealed:rotate-keys").await.assert_exit_code(1);
    assert_eq!(document_keys(contact.id).await?, [old_index]);

    let document = ClientDocument::parse("123.456.789-09").expect("a valid CPF");
    let writer = Writer {
        member_id: None,
        user_id: None,
    };
    client_documents::save(firm.id, contact.id, &document, writer).await?;
    let saved = contact_match_index(firm.id, ContactMatchKind::Document, document.number())?;
    assert_eq!(document_keys(contact.id).await?, [saved]);
    Ok(())
}

async fn document_keys(contact_id: i64) -> laravel::Result<Vec<String>> {
    db::query!("SELECT key_index FROM contact_match_keys WHERE contact_id = {contact_id} AND kind = 'document'")
        .select_as::<String>()
        .await
}
