//! What changes no figure still works in a closed month: merging contacts, and encrypting again with a new key.

use super::records::case_of_a_client;
use super::{emit, june_draft, office};
use app::models::Contact;
use app::services::contact_merge;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::{self, query};
use laravel::model::create;
use laravel::testing::prelude::*;

const PREVIOUS_KEY: &str = "test-only-old-key-for-closing-52";

/// Runs the checks that wait for the commit of the records. A test never commits, and they would run after the closing.
async fn commit_checks_run() -> laravel::Result<()> {
    for mode in ["SET CONSTRAINTS ALL IMMEDIATE", "SET CONSTRAINTS ALL DEFERRED"] {
        db::default_connection()?.query(mode).statement().await?;
    }
    Ok(())
}

#[laravel::test]
async fn contacts_are_merged_after_the_closing(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let firm = office.firm.id;
    let (_, source) = case_of_a_client(&office).await?;
    let paid = office.fees_from(source, 80_000, "2027-06").await?;
    let bill = office.title("receber", 40_000, "2027-06-01").await?;
    query!("INSERT INTO finance_title_links(firm_id,title_id,contact_id) VALUES({firm},{bill},{source})")
        .insert()
        .await?;
    commit_checks_run().await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    let target =
        create!(Contact::factory() { firm_id: firm, contact_type: "client", status: "active", name: "Cliente certo" })
            .await?;
    Box::pin(contact_merge::merge(&office.admin, firm, source, target.id)).await?;
    let moved = query!(
        "SELECT (SELECT contact_id FROM finance_entry_links WHERE firm_id={firm} AND entry_id={paid}),
                (SELECT contact_id FROM finance_title_links WHERE firm_id={firm} AND title_id={bill})"
    )
    .select_one_as::<(Option<i64>, Option<i64>)>()
    .await?;
    assert_eq!(moved, Some((Some(target.id), Some(target.id))));
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn a_new_key_reaches_the_records_of_a_closed_month(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let firm = office.firm.id;
    let bill = office.title("pagar", 40_000, "2027-06-01").await?;
    let invoice = june_draft(&office).await?;
    emit(&office, invoice, "2027-06-10").await?;
    office.close_june().await?;
    let june = office.books("2027-06").await?;
    let old = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?.encrypt_string("Texto antigo")?;
    query!("UPDATE finance_titles SET description={old} WHERE id={bill}")
        .update()
        .await?;
    let rotating = |on: &'static str| query!("SELECT set_config('actaz.invoice_key_rotation',{on},false)");
    rotating("on").statement().await?;
    query!("UPDATE invoices SET free_text_encrypted={old} WHERE id={invoice}")
        .update()
        .await?;
    rotating("off").statement().await?;
    app.command("sealed:rotate-keys").await.assert_successful();
    let texts = query!(
        "SELECT (SELECT description FROM finance_titles WHERE firm_id={firm} AND id={bill}),
                (SELECT free_text_encrypted FROM invoices WHERE firm_id={firm} AND id={invoice})"
    )
    .select_one_as::<(Encrypted<String>, Encrypted<String>)>()
    .await?
    .expect("the records");
    for text in [texts.0, texts.1] {
        assert_eq!((text.as_str(), text.uses_previous_key()), ("Texto antigo", false));
    }
    assert_eq!(office.books("2027-06").await?, june);
    Ok(())
}
