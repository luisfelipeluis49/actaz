use super::*;

#[laravel::test]
async fn invoice_expense_reservations_serialize_reimbursement_and_release_on_cancellation(
    _: Application,
) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let missing_receipt = reimbursable_expense(firm.id, admin.id, case.id, 3_000).await?;
    assert!(
        invoicing::create_draft_with_expenses(
            firm.id,
            client.id,
            &[],
            &[missing_receipt],
            "2027-02-01",
            false,
            None,
            None,
            admin.id
        )
        .await
        .is_err()
    );
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={missing_receipt}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None
    );
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 12_345).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let expense_ids = [expense_id];
    let first = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    );
    let second = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    );
    let (first, second) = tokio::join!(first, second);
    assert_ne!(
        first.is_ok(),
        second.is_ok(),
        "only one concurrent invoice may reserve an expense"
    );
    let draft = first
        .ok()
        .or_else(|| second.ok())
        .expect("one invoice reservation succeeds");
    assert!(
        invoicing::create_draft_with_expenses(
            firm.id,
            client.id,
            &[],
            &[expense_id],
            "2027-02-01",
            false,
            None,
            None,
            admin.id
        )
        .await
        .is_err(),
        "a reserved expense cannot be billed twice"
    );
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(draft)
    );
    assert!(
        invoicing::draft_items(firm.id, draft)
            .await?
            .iter()
            .any(|item| item.kind == "despesa"
                && item.amount_cents == "12345"
                && item.description == "Reembolso de despesas")
    );
    let item_id =
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.item_added'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"despesa","item_id":item_id}));
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(
        case_expenses::request_reimbursement(firm.id, &[expense_id], "2027-02-28", member_id, admin.id)
            .await
            .is_err(),
        "an invoice reservation blocks a separate reimbursement title"
    );
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    assert_eq!(
        invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?,
        "2027/000001"
    );
    let title = query!("SELECT expense_receivable_title_id FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert_eq!(
        query!("SELECT amount_cents FROM finance_titles WHERE firm_id={firm.id} AND id={title}")
            .scalar::<i64>()
            .await?,
        Some(12_345)
    );
    assert_eq!(query!("SELECT code FROM finance_categories fc JOIN finance_titles ft ON ft.firm_id=fc.firm_id AND ft.category_id=fc.id WHERE ft.firm_id={firm.id} AND ft.id={title}")
        .scalar::<String>().await?.as_deref(),Some("reembolso_despesas"));
    assert_eq!(query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND subject_id={draft} AND action='finance.invoice.issued'")
        .scalar::<serde_json::Value>().await?.unwrap(),json!({"kind":"invoice","expense_title_id":title}));
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    invoicing::cancel(firm.id, draft, "Cancelamento para liberar despesa", admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id,status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .select_one_as::<(Option<i64>, String)>()
            .await?
            .unwrap(),
        (None, "registrada".to_owned())
    );
    assert_eq!(query!("SELECT active FROM case_expense_title_links WHERE firm_id={firm.id} AND expense_id={expense_id} AND title_id={title}")
        .scalar::<bool>().await?,Some(false));
    Ok(())
}

#[laravel::test]
async fn opposing_receipt_reduces_draft_amount_until_the_line_is_refreshed(_: Application) -> laravel::Result<()> {
    let _receipt_disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let (firm, admin, client, case) = setup().await?;
    let expense_id = reimbursable_expense(firm.id, admin.id, case.id, 10_000).await?;
    add_expense_receipt(firm.id, expense_id).await?;
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let account_id = bank_account(firm.id, admin.id).await?;
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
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
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    let error = invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id)
        .await
        .unwrap_err();
    assert!(format!("{error:?}").contains("O valor a reembolsar da despesa mudou; atualize o rascunho"));
    invoicing::refresh_case_expense_item(
        firm.id,
        draft,
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'")
            .scalar::<i64>()
            .await?
            .unwrap(),
        admin.id,
    )
    .await?;
    assert_eq!(
        query!(
            "SELECT amount_cents FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'"
        )
        .scalar::<i64>()
        .await?,
        Some(6_000),
    );
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    assert_eq!(
        query!("SELECT expense_cents FROM invoices WHERE firm_id={firm.id} AND id={draft}")
            .scalar::<i64>()
            .await?,
        Some(6_000),
    );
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
    let expense_ids = [first, second];
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &expense_ids,
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let fee_category =
        query!("SELECT id FROM finance_categories WHERE firm_id={firm.id} AND code='honorarios_contratuais'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::emit(firm.id, draft, fee_category, "2027-02-28", "2027-02-01", admin.id).await?;
    let title_id = query!("SELECT expense_receivable_title_id FROM invoices WHERE firm_id={firm.id} AND id={draft}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let account_id = bank_account(firm.id, admin.id).await?;
    let member_id = query!("SELECT id FROM firm_user WHERE firm_id={firm.id} AND user_id={admin.id}")
        .scalar::<i64>()
        .await?
        .unwrap();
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
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client.id,
        &[],
        &[expense_id],
        "2027-02-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 3_000).await?;
    let other_draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-02-01", false, None, None, admin.id).await?;
    assert!(
        db::transaction(async |tx| {
            tx.query("SELECT set_config('actaz.case_expense_invoice','on',true)")
                .statement()
                .await?;
            tx.query("UPDATE case_expenses SET invoice_id=$1 WHERE firm_id=$2 AND id=$3")
                .bind(other_draft)
                .bind(firm.id)
                .bind(expense_id)
                .update()
                .await?;
            Ok(())
        })
        .await
        .is_err(),
        "direct reservation reassignment between drafts must fail"
    );
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(draft),
    );
    let item_id =
        query!("SELECT id FROM invoice_items WHERE firm_id={firm.id} AND invoice_id={draft} AND kind='despesa'")
            .scalar::<i64>()
            .await?
            .unwrap();
    invoicing::remove_draft_item(firm.id, draft, item_id, admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None,
    );
    assert!(query!("INSERT INTO invoice_items(firm_id,invoice_id,kind,case_expense_id,description,amount_cents,legal_case_id_snapshot,case_number_snapshot)
        VALUES({firm.id},{draft},'despesa',{expense_id},'Reembolso de despesas',8000,{case.id},'case reference')")
        .insert().await.is_err(), "a reimbursement line without a reservation must fail at the database");
    invoicing::add_case_expense(firm.id, draft, expense_id, admin.id).await?;
    invoicing::delete_draft(firm.id, draft, admin.id).await?;
    assert_eq!(
        query!("SELECT invoice_id FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<Option<i64>>()
            .await?
            .flatten(),
        None,
    );
    invoicing::delete_draft(firm.id, other_draft, admin.id).await?;
    Ok(())
}
