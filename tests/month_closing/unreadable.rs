//! One reason of a reopened month that no key opens (#519): the page of the closing and its history stay.

use super::*;
use crate::common::encrypted::{assert_opens, lose};

#[laravel::test]
async fn the_history_keeps_the_month_whose_reason_is_lost(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    office.rent(500, "2027-06-10", "2027-06-01").await?;
    office.close_june().await?;
    month_closing::reopen(office.firm.id, office.admin.id, june(), "Faltava uma conta").await?;
    let closure = query!("SELECT id FROM finance_month_closures WHERE firm_id = {office.firm.id}")
        .scalar::<i64>()
        .await?
        .expect("closure");
    lose("finance_month_closures", "reopen_reason_encrypted", closure).await?;

    assert_opens(&app, &office.admin, &format!("{PAGE}?month=2027-06"), "2027-06").await;
    assert_eq!(month_closing::history(office.firm.id).await?.len(), 1);
    Ok(())
}
