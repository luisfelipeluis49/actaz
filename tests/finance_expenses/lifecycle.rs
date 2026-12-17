use crate::common::finance::category_id;
use app::services::{case_expenses, finance};
use laravel::crypt::Encrypted;
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{account, add_receipt, expense, setup};

#[laravel::test]
async fn expenses_can_be_edited_cancelled_but_never_deleted(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id(firm.id, "custas_adiantadas").await?,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let cipher = query!("SELECT description_encrypted FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!cipher.contains("Custas de diligência"));
    let updated = case_expenses::update(
        firm.id,
        expense_id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-11",
            amount_cents: 15_000,
            category_id: category_id(firm.id, "custas_adiantadas").await?,
            description: "Despesa atualizada",
            supplier: Some("Fornecedor atualizado"),
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-11"),
            payment_account_id: None,
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await;
    assert!(updated.is_ok());
    assert!(
        case_expenses::cancel(firm.id, expense_id, "Lançamento duplicado", admin_member, admin.id)
            .await
            .is_ok()
    );
    assert!(
        query!("DELETE FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .statement()
            .await
            .is_err()
    );
    let audit = query!("SELECT action,metadata FROM activity_log WHERE firm_id={firm.id} AND subject_type='CaseExpense' AND subject_id={expense_id} ORDER BY id")
        .select_as::<(String,serde_json::Value)>().await?;
    assert_eq!(
        audit.iter().map(|row| row.0.as_str()).collect::<Vec<_>>(),
        vec![
            "finance.expense.created",
            "finance.expense.updated",
            "finance.expense.cancelled"
        ]
    );
    assert_eq!(audit[0].1, json!({"kind":"expense"}));
    assert!(audit.iter().all(|row| row.1 == json!({"kind":"expense"})));
    Ok(())
}

#[laravel::test]
async fn reimbursement_requires_receipts_creates_title_and_finishes_on_settlement(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let expense_id = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let expense_id_2 = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let titles_before = query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let missing = case_expenses::request_reimbursement(
        firm.id,
        &[expense_id, expense_id_2],
        "2027-05-10",
        admin_member,
        admin.id,
    )
    .await
    .unwrap_err();
    let missing_message = format!("{missing:?}");
    assert!(missing_message.contains(&expense_id.to_string()));
    assert!(missing_message.contains(&expense_id_2.to_string()));
    assert!(missing_message.contains("comprovante"));
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
            .scalar::<i64>()
            .await?,
        Some(titles_before)
    );
    let response = app
        .post("/erp/financeiro/despesas/reembolsos")
        .acting_as(&admin)
        .header("accept", "application/json")
        .json(json!({"expense_ids":[expense_id,expense_id_2],"due_on":"2027-05-10"}))
        .await;
    response.assert_status(422);
    let body = response.text().to_owned();
    assert!(body.contains(&expense_id.to_string()));
    assert!(body.contains(&expense_id_2.to_string()));
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    let queue = case_expenses::list_unbilled_reimbursable(firm.id, client_id).await?;
    assert_eq!(queue.iter().map(|item| item.id).collect::<Vec<_>>(), vec![expense_id]);
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-05-10", admin_member, admin.id).await?;
    assert!(
        case_expenses::list_unbilled_reimbursable(firm.id, client_id)
            .await?
            .is_empty()
    );
    let title = query!(
        "SELECT description,amount_cents,due_on::text FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}"
    )
    .select_one_as::<(Encrypted<String>, i64, String)>()
    .await?
    .unwrap();
    assert_eq!(title.0.as_str(), "Reembolso de despesas — Ref. 04/2027");
    assert_eq!(title.1, 12_345);
    assert_eq!(title.2, "2027-05-10");
    assert_eq!(
        query!("SELECT multa_bps,encargos_mode,contratual_monthly_bps FROM finance_title_charges WHERE firm_id={firm.id} AND title_id={title_id}")
            .select_one_as::<(i32, String, Option<i32>)>()
            .await?,
        Some((0, "legal".into(), None))
    );
    assert_eq!(
        query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.expense.reimbursement_requested' AND subject_id={title_id}")
            .scalar::<serde_json::Value>()
            .await?,
        Some(json!({"kind":"reembolso","expense_ids":[expense_id]}))
    );
    assert_eq!(
        query!("SELECT contact_id FROM finance_title_links WHERE firm_id={firm.id} AND title_id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(client_id)
    );
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    assert!(
        query!("DELETE FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .statement()
            .await
            .is_err()
    );
    let account_id = account(firm.id, &admin).await?;
    finance::settle_title(
        firm.id,
        title_id,
        finance::NewSettlement {
            account_id,
            principal_cents: 12_345,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-05-10",
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("reembolsada")
    );
    assert_eq!(
        query!("SELECT funding_state FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("adiantada_escritorio_ja_reembolsada")
    );
    Ok(())
}
