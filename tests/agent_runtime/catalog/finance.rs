//! `resumo_financeiro`: totals of the firm's open titles, formatted from cents, and nothing that names a title.

use super::{Desk, WEDNESDAY, assert_not_disclosed, setup_firm_and_admin};
use crate::common::finance::{category, member_id};
use crate::common::members::member_with_permissions;
use crate::common::parse::instant;
use app::models::{Firm, User};
use app::services::finance;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const TOOL: &str = "resumo_financeiro";
pub(super) const DESCRIPTION: &str = "Honorários da família Quintana";

async fn seed_title(firm_id: i64, admin: &User, kind: (&str, &str), due: (&str, i64)) -> laravel::Result<i64> {
    seed_linked_title(firm_id, admin, kind, due, (None, None)).await
}

/// `links` are the contact and the case of the title.
pub(super) async fn seed_linked_title(
    firm_id: i64,
    admin: &User,
    (kind, category_code): (&str, &str),
    (due_on, cents): (&str, i64),
    links: (Option<i64>, Option<i64>),
) -> laravel::Result<i64> {
    let title = finance::NewTitle {
        kind,
        category_id: category(firm_id, category_code).await?,
        default_account_id: None,
        contact_id: links.0,
        legal_case_id: links.1,
        description: DESCRIPTION,
        document_number: None,
        issued_on: "2029-01-01",
        due_on,
        competence_month: "2029-01-01",
        amount_cents: cents,
        installments: 1,
        created_by: member_id(firm_id, admin.id).await?,
        audit_user_id: admin.id,
    };
    Ok(finance::create_titles(firm_id, title).await?[0])
}

/// Receives part of the title, so only the rest of it is still open.
pub(super) async fn receive(firm_id: i64, admin: &User, title_id: i64, cents: i64) -> laravel::Result<()> {
    let account = finance::NewAccount {
        kind: "banco",
        name: "Conta de teste",
        bank_code: None,
        branch: None,
        account_number: None,
        opening_balance_cents: 0,
        opened_on: "2029-01-01",
        audit_user_id: admin.id,
    };
    let settlement = finance::NewSettlement {
        account_id: finance::create_account(firm_id, account).await?,
        principal_cents: cents,
        acrescimo_cents: 0,
        desconto_cents: 0,
        paid_on: "2029-03-10",
        created_by: member_id(firm_id, admin.id).await?,
        audit_user_id: admin.id,
    };
    finance::settle_title(firm_id, title_id, settlement).await?;
    Ok(())
}

pub(super) const RECEIVABLE: (&str, &str) = ("receber", "honorarios_contratuais");
pub(super) const PAYABLE: (&str, &str) = ("pagar", "aluguel");

#[laravel::test]
async fn sums_open_and_overdue_titles_of_the_period(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let partial = seed_title(firm.id, &admin, RECEIVABLE, ("2029-03-20", 150_000)).await?;
    receive(firm.id, &admin, partial, 26_544).await?;
    seed_title(firm.id, &admin, RECEIVABLE, ("2029-04-10", 100_000)).await?;
    seed_title(firm.id, &admin, RECEIVABLE, ("2029-02-01", 50_005)).await?;
    seed_title(firm.id, &admin, RECEIVABLE, ("2029-09-01", 999_999)).await?;
    seed_title(firm.id, &admin, PAYABLE, ("2029-03-14", 320_000)).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    let result = &output.result;
    assert_eq!(
        (&result["from"], &result["to"]),
        (&json!("2029-03-14"), &json!("2029-04-13"))
    );
    let receivable = json!({
        "open_in_period": "R$ 2.234,56",
        "open_in_period_count": 2,
        "overdue": "R$ 500,05",
        "overdue_count": 1,
    });
    assert_eq!(result["receivable"], receivable);
    // A title due today is open, not overdue.
    let payable = json!({
        "open_in_period": "R$ 3.200,00",
        "open_in_period_count": 1,
        "overdue": "R$ 0,00",
        "overdue_count": 0,
    });
    assert_eq!(result["payable"], payable);
    assert_eq!(result["source_ref"], "financeiro:0");
    assert_eq!(output.citations[0].ref_key, "financeiro:0");
    assert_not_disclosed(&output, &[DESCRIPTION, "Quintana"]);
    Ok(())
}

#[laravel::test]
async fn the_period_the_firm_and_the_permission_are_checked(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    seed_title(firm.id, &admin, RECEIVABLE, ("2029-03-20", 150_000)).await?;
    let desk = Desk::open(&firm, &admin).await?;
    let longest = json!({ "from": "2029-03-01", "to": "2029-05-30" });
    desk.expect("ok", TOOL, longest).await?;
    for arguments in [
        json!({ "from": "2029-03-01", "to": "2029-05-31" }),
        json!({ "from": "2029-03-20", "to": "2029-03-19" }),
        json!({ "from": "março" }),
    ] {
        desk.expect("error", TOOL, arguments).await?;
    }

    let outsider = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    let output = desk.expect("denied", TOOL, json!({})).await?;
    assert_not_disclosed(&output, &["R$"]);

    let other_firm = create!(Firm::factory() {}).await?;
    let neighbour = member_with_permissions(&other_firm, &["agentes.usar", "finance.view"]).await?;
    let desk = Desk::open(&other_firm, &neighbour).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(output.result["receivable"]["open_in_period"], "R$ 0,00");
    Ok(())
}
