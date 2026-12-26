//! One line of a statement or one entry whose text no key opens (#519): the page opens, and only that line cannot
//! become an entry.

use super::*;
use crate::common::encrypted::{assert_opens, lose, stored};
use crate::common::finance::category;
use crate::common::members::member;
use serde_json::json;

const APRIL: &str = "from=2027-04&until=2027-04";

struct Desk {
    firm: Firm,
    admin: User,
    account: i64,
    line: i64,
}

async fn desk() -> laravel::Result<Desk> {
    let (firm, admin, _) = setup().await?;
    let account = account(firm.id, "Conta conciliada", 0).await?;
    let who = (member(firm.id, admin.id).await?, admin.id);
    imported_line(firm.id, account, who, ("legivel-1", 1_000)).await?;
    let line = imported_line(firm.id, account, who, ("perdida-1", 2_000)).await?;
    lose("bank_statement_lines", "memo_encrypted", line).await?;
    Ok(Desk {
        firm,
        admin,
        account,
        line,
    })
}

#[laravel::test]
async fn the_page_lists_the_lost_line_and_entry_beside_the_others(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let (firm_id, admin) = (desk.firm.id, &desk.admin);
    let revenue = category(firm_id, "honorarios_contratuais").await?;
    let author = member(firm_id, admin.id).await?;
    let written = async |text: &'static str| {
        let day = "2027-04-04";
        entry(
            firm_id,
            desk.account,
            revenue,
            2_000,
            "entrada",
            day,
            text,
            author,
            admin.id,
        )
        .await
    };
    written("Lançamento legível").await?;
    let damaged = written("Lançamento perdido").await?;
    lose("finance_entries", "description", damaged).await?;

    let page = format!("{PATH}?account_id={}&{APRIL}", desk.account);
    assert_opens(&app, admin, &page, "Linha fictícia de teste").await;
    assert_opens(&app, admin, &page, "Lançamento legível").await;
    Ok(())
}

#[laravel::test]
async fn a_lost_line_is_refused_as_an_entry_and_can_still_be_ignored(app: Application) -> laravel::Result<()> {
    let desk = desk().await?;
    let before = stored("bank_statement_lines", "memo_encrypted", desk.line).await?;
    let revenue = category(desk.firm.id, "honorarios_contratuais").await?;
    let refused = app
        .post(format!("{PATH}/linhas/{}/lancamento", desk.line))
        .acting_as(&desk.admin)
        .header("accept", "application/json")
        .json(json!({ "category_id": revenue }))
        .await;
    refused.assert_status(422);
    assert!(refused.text().contains("ilegível"), "{}", refused.text());
    let entries = query!("SELECT count(*) FROM finance_entries WHERE firm_id = {desk.firm.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(entries, Some(0), "no entry has the words of the notice");

    app.post(format!("{PATH}/linhas/{}/ignorar", desk.line))
        .acting_as(&desk.admin)
        .json(json!({ "reason": "Lançada no livro-caixa" }))
        .await
        .assert_redirect();
    assert_eq!(
        stored("bank_statement_lines", "memo_encrypted", desk.line).await?,
        before
    );
    Ok(())
}
