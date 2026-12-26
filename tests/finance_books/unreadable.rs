//! The files for the accountant and the note about a tax proceeding, with a text that no key opens (#519).

use super::*;
use crate::common::encrypted::{NOT_READABLE, PLACEHOLDER, lose, stored};
use crate::common::finance::category;
use app::services::finance_books;

#[laravel::test]
async fn the_file_for_the_accountant_keeps_the_lost_entry(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_on(&app, "2027-04-30").await?;
    let bank = account(firm.id, &admin, "Conta").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let (day, month) = ("2027-04-02", "2027-04-01");
    let written = async |text: &'static str| {
        entry(
            firm.id, &admin, bank, revenue, "entrada", day, month, 100, text, None, None,
        )
        .await
    };
    written("Entrada legível").await?;
    lose("finance_entries", "description", written("Entrada perdida").await?).await?;

    let ledger = finance_books::accountant_csv(firm.id, admin.id, "ledger", "2027-04", "2027-04").await?;
    assert!(
        ledger.contains("Entrada legível") && ledger.contains(NOT_READABLE),
        "{ledger}"
    );
    assert!(!ledger.contains(PLACEHOLDER));
    Ok(())
}

#[laravel::test]
async fn the_note_of_a_tax_proceeding_survives_a_blank_save(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let save = async |note: &str| finance_books::set_tax_proceeding(firm.id, true, Some(note), admin.id).await;
    save("Auto de infração 12").await?;
    let column = "finance_tax_proceeding_note_encrypted";
    let kept = lose("firms", column, firm.id).await?;

    let shown = finance_books::tax_proceeding(firm.id).await?;
    assert!(shown.open && shown.note_unreadable && shown.note.is_none());
    save("").await?;
    assert_eq!(stored("firms", column, firm.id).await?, Some(kept));
    assert!(save(PLACEHOLDER).await.is_err());
    save("Auto de infração 13").await?;
    assert!(save("").await.is_err(), "a note that can be read is still required");
    Ok(())
}
