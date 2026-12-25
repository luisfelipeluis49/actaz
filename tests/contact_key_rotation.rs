use app::models::contact_consent::ContactConsent;
use app::models::{Contact, Firm};
use laravel::crypt::{Cipher, Encrypter};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

const PREVIOUS_KEY: &str = "test-only-old-key-for-crm-rotate";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

async fn seed_previous_key_evidence(firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let subject = previous.encrypt_string("Private subject")?;
    let description = previous.encrypt_string("Private description")?;
    let ip_address = previous.encrypt_string("192.0.2.10")?;
    let user_agent = previous.encrypt_string("CRM rotation test")?;
    db::query!(
        "UPDATE contacts SET subject = {subject}, description = {description}
                WHERE firm_id = {firm_id} AND id = {contact_id}"
    )
    .update()
    .await?;
    let grant_id = db::query!(
        "INSERT INTO contact_consents
         (firm_id, contact_id, purpose, status, text_version, text_hash, recorded_at, channel, ip_address, user_agent)
         VALUES ({firm_id}, {contact_id}, 'service_sensitive_data', 'active', 'test.v1', repeat('a', 64),
                 '2026-12-03T10:00:00Z', 'website_form', {ip_address}, {user_agent}) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(grant_id)
}

fn assert_rotated_fields(
    contact: &Contact,
    grant: &ContactConsent,
    evidence: &serde_json::Value,
) -> laravel::Result<()> {
    assert_eq!(contact.read_subject(), Ok(Some("Private subject")));
    assert_eq!(contact.read_description(), Ok(Some("Private description")));
    assert!(!contact.subject.uses_previous_key() && !contact.description.uses_previous_key());
    for (field, plaintext) in [
        (grant.ip_address.clone().unwrap(), "192.0.2.10"),
        (grant.user_agent.clone().unwrap(), "CRM rotation test"),
    ] {
        assert!(!field.uses_previous_key());
        assert_eq!(field.as_str(), plaintext);
    }
    assert_eq!(&serde_json::to_value(grant)?, evidence);
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn rotates_triage_and_consent_ciphertext_without_changing_evidence(app: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let grant_id = seed_previous_key_evidence(firm.id, contact.id).await?;

    let existing = ContactConsent::query()
        .filter(ContactConsent::firm_id.eq(firm.id) & ContactConsent::id.eq(grant_id))
        .first_or_fail()
        .await?;
    assert!(existing.ip_address.as_ref().unwrap().uses_previous_key());
    let evidence = serde_json::to_value(&existing)?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let contact = Contact::query()
        .filter(Contact::firm_id.eq(firm.id) & Contact::id.eq(contact.id))
        .first_or_fail()
        .await?;
    let grant = ContactConsent::query()
        .filter(ContactConsent::firm_id.eq(firm.id) & ContactConsent::id.eq(grant_id))
        .first_or_fail()
        .await?;
    assert_rotated_fields(&contact, &grant, &evidence)?;
    assert!(
        db::query!("UPDATE contact_consents SET text_version = 'edited' WHERE firm_id = {firm.id} AND id = {grant_id}")
            .update()
            .await
            .unwrap_err()
            .to_string()
            .contains("append-only")
    );
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn rotates_interaction_summary_and_restores_append_only_guard(app: Application) -> laravel::Result<()> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let author = app::models::FirmUser::query()
        .filter(app::models::FirmUser::firm_id.eq(firm.id))
        .first_or_fail()
        .await?;
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let previous = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let old_summary = previous.encrypt_string("Historic summary")?;
    let id = db::query!(
        "INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
         VALUES ({firm.id}, {contact.id}, {author.user_id}, 'nota', 'interna', '2026-12-03T10:00:00Z', {old_summary})
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    app.command("sealed:rotate-keys").await.assert_successful();
    let row = db::query!("SELECT summary, author_user_id, kind, direction FROM contact_interactions WHERE firm_id = {firm.id} AND id = {id}")
        .select_one().await?.unwrap();
    let summary: laravel::crypt::Encrypted<String> = row.try_get("summary")?;
    assert!(!summary.uses_previous_key());
    assert_eq!(summary.as_str(), "Historic summary");
    assert_eq!(row.try_get::<i64>("author_user_id")?, author.user_id);
    assert_eq!(row.try_get::<String>("kind")?, "nota");
    assert_eq!(row.try_get::<String>("direction")?, "interna");
    assert!(
        db::query!("UPDATE contact_interactions SET summary = {old_summary} WHERE firm_id = {firm.id} AND id = {id}")
            .update()
            .await
            .unwrap_err()
            .to_string()
            .contains("append-only")
    );
    Ok(())
}
