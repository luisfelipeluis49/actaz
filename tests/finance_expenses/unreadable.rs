//! One expense or receipt that no key opens (#519): the lists stay, and a save without a new text keeps the bytes.

use super::*;
use crate::common::encrypted::{PLACEHOLDER, assert_opens, lose, stored};
use serde_json::{Value, json};

const LIST: &str = "/erp/financeiro/despesas";

struct Desk {
    admin: User,
    case: LegalCase,
    category: i64,
    healthy: i64,
    damaged: i64,
}

async fn desk() -> laravel::Result<Desk> {
    let (firm, admin, _, case, _, _) = setup().await?;
    let healthy = custas_expense(firm.id, &admin, case.id, "paga_pelo_cliente", false).await?;
    let damaged = custas_expense(firm.id, &admin, case.id, "paga_pelo_cliente", false).await?;
    Ok(Desk {
        category: category(firm.id, "custas_adiantadas").await?,
        admin,
        case,
        healthy,
        damaged,
    })
}

impl Desk {
    fn form(&self, description: &str, supplier: &str) -> Value {
        json!({
            "legal_case_id": self.case.id, "incurred_on": "2027-04-11", "amount_brl": "123,45",
            "category_id": self.category, "description": description, "supplier": supplier, "reimbursable": false,
            "funding_state": "paga_pelo_cliente", "paid_on": null, "payment_account_id": null
        })
    }

    async fn save(&self, app: &Application, form: Value) -> laravel::testing::TestResponse {
        app.put(format!("{LIST}/{}", self.damaged))
            .acting_as(&self.admin)
            .header("accept", "application/json")
            .json(form)
            .await
    }
}

#[laravel::test]
async fn the_expenses_open_and_a_blank_save_keeps_what_is_lost(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let description = lose("case_expenses", "description_encrypted", desk.damaged).await?;
    let supplier = lose("case_expenses", "supplier_encrypted", desk.damaged).await?;
    let in_case = format!("/erp/juridico/cases/{}/despesas", desk.case.id);
    for page in [LIST, in_case.as_str()] {
        assert_opens(&app, &desk.admin, page, "Custas de diligência").await;
    }

    desk.save(&app, desk.form("", "")).await.assert_redirect();
    let kept = async |column| stored("case_expenses", column, desk.damaged).await;
    assert_eq!(kept("description_encrypted").await?, Some(description));
    assert_eq!(kept("supplier_encrypted").await?, Some(supplier));

    desk.save(&app, desk.form(PLACEHOLDER, "")).await.assert_status(422);
    desk.save(&app, desk.form("Custas digitadas de novo", "Cartório novo"))
        .await
        .assert_redirect();
    let opened = laravel::crypt::decrypt_string(&kept("description_encrypted").await?.expect("text"))?;
    assert_eq!(opened, "Custas digitadas de novo");
    Ok(())
}

#[laravel::test]
async fn a_readable_expense_still_needs_a_description(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    desk.save(&app, desk.form("", "")).await.assert_status(422);
    Ok(())
}

/// The name of the file is only a name, but without its key the file itself is lost.
#[laravel::test]
async fn a_receipt_opens_without_its_name_and_says_when_it_is_lost(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let firm_id = desk.case.firm_id;
    let nameless = add_receipt(firm_id, desk.healthy).await?;
    let gone = add_receipt(firm_id, desk.damaged).await?;
    lose("case_expense_receipts", "original_name_encrypted", nameless).await?;
    lose("case_expense_receipts", "data_key_encrypted", gone).await?;

    assert_opens(&app, &desk.admin, LIST, "nota fiscal.pdf").await;
    let path = |id: i64| format!("/erp/financeiro/comprovantes/{id}");
    let file = app.get(path(nameless)).acting_as(&desk.admin).await;
    let file = file.assert_ok();
    let name = file.header("content-disposition").unwrap_or_default();
    assert!(name.ends_with(".pdf") && !name.contains("ileg"), "{name}");
    let lost = app.get(path(gone)).acting_as(&desk.admin).await;
    lost.assert_status(422);
    Ok(())
}
