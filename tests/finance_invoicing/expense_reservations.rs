use super::*;
use crate::common::finance::{category, invoice_draft_with_expenses};
use crate::common::members::member;

#[laravel::test]
async fn invoice_expense_reservations_serialize_reimbursement_and_release_on_cancellation(
    _: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    assert_expense_without_receipt_is_not_reserved(firm.id, admin.id, client.id, case.id).await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 12_345).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = reserve_concurrently(firm.id, admin.id, client.id, expense_id).await;
    assert!(
        invoice_draft_with_expenses(firm.id, admin.id, client.id, &[expense_id])
            .await
            .is_err(),
        "a reserved expense cannot be billed twice"
    );
    assert_eq!(expense_invoice_id(firm.id, expense_id).await?, Some(draft));
    assert_draft_has_expense_item(firm.id, draft).await?;
    let member_id = member(firm.id, admin.id).await?;
    assert!(
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-02-28", member_id, admin.id)
            .await
            .is_err(),
        "an invoice reservation blocks a separate reimbursement title"
    );
    let title = emit_and_assert_expense_title(firm.id, admin.id, draft).await?;
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    cancel_and_assert_expense_released(firm.id, admin.id, [draft, expense_id, title]).await?;
    Ok(())
}

async fn cancel_and_assert_expense_released(firm_id: i64, admin_id: i64, ids: [i64; 3]) -> laravel::Result<()> {
    let [draft, expense_id, title] = ids;
    invoicing::cancel(firm_id, draft, "Cancelamento para liberar despesa", admin_id).await?;
    assert_eq!(
        query!("SELECT invoice_id,status FROM case_expenses WHERE firm_id={firm_id} AND id={expense_id}")
            .select_one_as::<(Option<i64>, String)>()
            .await?
            .unwrap(),
        (None, "registrada".to_owned())
    );
    assert_eq!(query!("SELECT active FROM case_expense_title_links WHERE firm_id={firm_id} AND expense_id={expense_id} AND title_id={title}")
        .scalar::<bool>().await?,Some(false));
    Ok(())
}

async fn assert_expense_without_receipt_is_not_reserved(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
) -> laravel::Result<()> {
    let missing_receipt = reimbursable_expense(firm_id, admin_id, case_id, 3_000).await?;
    assert!(
        invoice_draft_with_expenses(firm_id, admin_id, client_id, &[missing_receipt])
            .await
            .is_err()
    );
    assert_eq!(expense_invoice_id(firm_id, missing_receipt).await?, None);
    Ok(())
}

/// Two drafts race for one expense: exactly one wins and its id is returned.
async fn reserve_concurrently(firm_id: i64, admin_id: i64, client_id: i64, expense_id: i64) -> i64 {
    let expense_ids = [expense_id];
    let first = invoice_draft_with_expenses(firm_id, admin_id, client_id, &expense_ids);
    let second = invoice_draft_with_expenses(firm_id, admin_id, client_id, &expense_ids);
    let (first, second) = tokio::join!(first, second);
    assert_ne!(
        first.is_ok(),
        second.is_ok(),
        "only one concurrent invoice may reserve an expense"
    );
    first
        .ok()
        .or_else(|| second.ok())
        .expect("one invoice reservation succeeds")
}

async fn assert_draft_has_expense_item(firm_id: i64, draft: i64) -> laravel::Result<()> {
    assert!(
        invoicing::draft_items(firm_id, draft, (0, false))
            .await?
            .iter()
            .any(|item| item.kind == "despesa"
                && item.amount_cents == "12345"
                && item.description == "Reembolso de despesas")
    );
    let item_id = expense_item_id(firm_id, draft).await?;
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.item_added'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"despesa","item_id":item_id}));
    Ok(())
}

/// Emits the draft, checks the reimbursement title it creates and returns the title id.
async fn emit_and_assert_expense_title(firm_id: i64, admin_id: i64, draft: i64) -> laravel::Result<i64> {
    let fee_category = category(firm_id, "honorarios_contratuais").await?;
    assert_eq!(
        invoicing::emit(firm_id, draft, fee_category, "2027-02-28", "2027-02-01", admin_id).await?,
        "2027/000001"
    );
    let title = query!("SELECT expense_receivable_title_id FROM invoices WHERE firm_id={firm_id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm_id} AND id={title}")
            .scalar::<i64>()
            .await?,
        Some(12_345)
    );
    assert_eq!(query!("SELECT code FROM finance_categories fc JOIN finance_titles ft ON ft.firm_id=fc.firm_id AND ft.category_id=fc.id WHERE ft.firm_id={firm_id} AND ft.id={title}")
        .scalar::<String>().await?.as_deref(),Some("reembolso_despesas"));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm_id} AND subject_id={draft} AND action='finance.invoice.issued'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"invoice","expense_title_id":title}));
    Ok(title)
}

#[laravel::test]
async fn opposing_receipt_reduces_draft_amount_until_the_line_is_refreshed(_: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 10_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoice_draft_with_expenses(firm.id, admin.id, client.id, &[expense_id]).await?;
    let account_id = bank_account(firm.id, admin.id).await?;
    let member_id = member(firm.id, admin.id).await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        expense_id,
        account_id,
        4_000,
        "2027-02-10",
        member_id,
        admin.id,
    )
    .await?;
    assert_emit_requires_refresh(firm.id, admin.id, draft).await?;
    let item_id = expense_item_id(firm.id, draft).await?;
    invoicing::refresh_case_expense_item(firm.id, draft, item_id, admin.id).await?;
    assert_eq!(
        query!(
            "SELECT amount_cents FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'"
        )
        .scalar::<i64>()
        .await?,
        Some(6_000),
    );
    let fee_category = category(firm.id, "honorarios_contratuais").await?;
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    assert_eq!(
        query!("SELECT expense_cents FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<i64>()
            .await?,
        Some(6_000),
    );
    Ok(())
}

async fn assert_emit_requires_refresh(firm_id: i64, admin_id: i64, draft: i64) -> laravel::Result<()> {
    let fee_category = category(firm_id, "honorarios_contratuais").await?;
    let error = invoicing::emit(firm_id, draft, fee_category, "2027-02-28", "2027-02-01", admin_id)
        .await
        .unwrap_err();
    assert!(format!("{error:?}").contains("O valor a reembolsar da despesa mudou; atualize o rascunho"));
    Ok(())
}

#[laravel::test]
async fn opposing_receipt_on_an_issued_invoice_allocates_to_the_recorded_second_expense(
    _: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let first = reimbursable_expense(firm.id, admin.id, case.id, 10_000).await?;
    let second = reimbursable_expense(firm.id, admin.id, case.id, 10_000).await?;
    add_expense_receipt(firm.id, first).await?;
    add_expense_receipt(firm.id, second).await?;
    let draft = invoice_draft_with_expenses(firm.id, admin.id, client.id, &[first, second]).await?;
    let fee_category = category(firm.id, "honorarios_contratuais").await?;
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    let title_id = query!("SELECT expense_receivable_title_id FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let account_id = bank_account(firm.id, admin.id).await?;
    let member_id = member(firm.id, admin.id).await?;
    let entry_id =
        case_expenses::opponent_reimbursement(firm.id, second, account_id, 4_000, "2027-02-10", member_id, admin.id)
            .await?;
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={entry_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        query!("SELECT expense_id,amount_cents,source FROM case_expense_settlement_allocations WHERE firm_id={firm.id} AND settlement_id={settlement_id}")
            .select_one_as::<(i64,i64,String)>().await?,
        Some((second, 4_000, "opposing_party".to_owned())),
    );
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={title_id}")
            .scalar::<i64>()
            .await?,
        Some(20_000),
    );
    Ok(())
}

#[laravel::test]
async fn invoice_expense_reservation_rejects_direct_reassignment_and_releases_on_line_or_draft_removal(
    _: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 8_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoice_draft_with_expenses(firm.id, admin.id, client.id, &[expense_id]).await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 3_000).await?;
    let other_draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    assert!(
        reassign_reservation(firm.id, expense_id, other_draft).await.is_err(),
        "direct reservation reassignment between drafts must fail"
    );
    assert_eq!(expense_invoice_id(firm.id, expense_id).await?, Some(draft));
    let item_id = expense_item_id(firm.id, draft).await?;
    invoicing::remove_draft_item(firm.id, draft, item_id, admin.id).await?;
    assert_eq!(expense_invoice_id(firm.id, expense_id).await?, None);
    assert!(query!("INSERT INTO invoice_items(firm_id,invoice_id,kind,case_expense_id,description,amount_cents,legal_case_id_snapshot,case_number_snapshot)
        VALUES({firm.id},{draft},'despesa',{expense_id},'Reembolso de despesas',8000,{case.id},'case reference')")
        .insert().await.is_err(), "a reimbursement line without a reservation must fail at the database");
    invoicing::add_case_expense(firm.id, draft, expense_id, admin.id).await?;
    invoicing::delete_draft(firm.id, draft, admin.id).await?;
    assert_eq!(expense_invoice_id(firm.id, expense_id).await?, None);
    invoicing::delete_draft(firm.id, other_draft, admin.id).await?;
    Ok(())
}

async fn reassign_reservation(firm_id: i64, expense_id: i64, invoice_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)")
            .statement()
            .await?;
        tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3")
            .bind(invoice_id)
            .bind(firm_id)
            .bind(expense_id)
            .update()
            .await?;
        Ok(())
    })
    .await
}

async fn expense_invoice_id(firm_id: i64, expense_id: i64) -> laravel::Result<Option<i64>> {
    Ok(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm_id} AND id={expense_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
    )
}

async fn expense_item_id(firm_id: i64, draft: i64) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM invoice_items WHERE firm_id={firm_id} AND invoice_id={draft} AND kind='despesa'")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}
