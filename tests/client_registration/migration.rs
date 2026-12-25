//! The numbers that two older places kept, moved into one.

use laravel::crypt;
use laravel::db::Transaction;

use super::*;

#[path = "../../database/migrations/2026_12_25_005130_keep_one_client_document.rs"]
mod one_document;

struct Old {
    contact: Contact,
    /// What the retention page or a capture had written on the contact.
    on_contact: &'static str,
    /// What an invoice had written.
    for_invoices: Option<(&'static str, &'static str)>,
}

async fn old(firm_id: i64, on_contact: &'static str, for_invoices: Option<&'static str>) -> laravel::Result<Old> {
    Ok(Old {
        contact: create!(Contact::factory() { firm_id: firm_id, contact_type: "client" }).await?,
        on_contact,
        for_invoices: for_invoices.map(|number| ("cpf", number)),
    })
}

async fn write_old(tx: &mut Transaction<'_>, old: &Old) -> laravel::Result<()> {
    tx.query("UPDATE contacts SET tax_document_encrypted = $1 WHERE id = $2")
        .bind(crypt::encrypt_string(old.on_contact)?)
        .bind(old.contact.id)
        .update()
        .await?;
    let Some((kind, number)) = old.for_invoices else {
        return Ok(());
    };
    tx.query(
        "INSERT INTO finance_contact_documents (firm_id, contact_id, document_kind, document_encrypted, updated_by)
         SELECT $1, $2, $3, $4, id FROM firm_user WHERE firm_id = $1 ORDER BY id LIMIT 1",
    )
    .bind(old.contact.firm_id)
    .bind(old.contact.id)
    .bind(kind)
    .bind(crypt::encrypt_string(number)?)
    .insert()
    .await?;
    Ok(())
}

/// The shape before the migration, with these numbers in it; then the migration.
async fn upgrade(numbers: &[&Old]) -> laravel::Result<()> {
    db::transaction(async |tx| {
        for statement in [
            "ALTER TABLE contacts DROP COLUMN contact_person",
            "ALTER TABLE finance_contact_documents ALTER COLUMN updated_by SET NOT NULL",
        ] {
            tx.query(statement).statement().await?;
        }
        for old in numbers {
            write_old(tx, old).await?;
        }
        one_document::migrate(tx).await
    })
    .await
}

#[laravel::test]
async fn valid_numbers_move_and_doubtful_ones_wait_for_a_person(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    let moved = old(firm_id, "11222333000181", None).await?;
    let copy = old(firm_id, "52998224725", Some("52998224725")).await?;
    let wrong = old(firm_id, "12345678901", None).await?;
    let different = old(firm_id, "11144477735", Some("52998224725")).await?;
    upgrade(&[&moved, &copy, &wrong, &different]).await?;

    for (old, number, to_review) in [
        (&moved, Some("11222333000181"), None),
        (&copy, Some("52998224725"), None),
        (&wrong, None, Some("••••8901")),
        (&different, Some("52998224725"), Some("••••7735")),
    ] {
        assert_eq!(number_of(&old.contact).await?.as_deref(), number);
        let left = client_documents::number_to_review(firm_id, old.contact.id).await?;
        assert_eq!(left.as_deref(), to_review);
    }

    // Saving the form with the number that is right settles the other one.
    let form = person(&different.contact.name, CPF);
    save(&app, &admin, &different.contact, form).await.assert_redirect();
    let left = client_documents::number_to_review(firm_id, different.contact.id).await?;
    assert_eq!(left, None);
    Ok(())
}
