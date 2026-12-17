use crate::common::finance::category_id;
use crate::common::members::membership_id;
use app::models::{Contact, LegalCase};
use app::services::{case_expenses, finance};
use laravel::crypt::Encrypted;
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::{account, add_receipt, expense, setup};

#[laravel::test]
async fn mixed_client_reimbursement_batch_is_rejected_without_creating_a_title(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let second_client =
        create!(Contact::factory() { firm_id: firm.id, contact_type: "client", name: "Outra cliente" }).await?;
    let second_case =
        create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(second_client.id), title: "Outro processo" })
            .await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let first = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    let second = expense(
        firm.id,
        &admin,
        second_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, first).await?;
    add_receipt(firm.id, second).await?;
    let titles_before = query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let error = case_expenses::request_reimbursement(firm.id, &[first, second], "2027-05-10", admin_member, admin.id)
        .await
        .unwrap_err();
    assert!(format!("{error:?}").contains("único cliente"));
    assert_eq!(
        query!("SELECT count(*) FROM finance_titles WHERE firm_id={firm.id}")
            .scalar::<i64>()
            .await?,
        Some(titles_before)
    );
    Ok(())
}

#[laravel::test]
async fn expense_lookup_and_invoice_queue_find_eligible_rows_behind_five_hundred_ineligible_rows(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let oldest = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2020-01-01",
            amount_cents: 10_000,
            category_id,
            description: "Despesa antiga",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2020-01-01"),
            payment_account_id: None,
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let encrypted = laravel::crypt::encrypt_string("Despesa mais nova sem recibo")?;
    query!("INSERT INTO case_expenses (firm_id,legal_case_id,incurred_on,amount_cents,category_id,description_encrypted,reimbursable,funding_state,paid_on,created_by)
        SELECT {firm.id},{legal_case.id},DATE '2022-01-01'+g,10000,{category_id},{encrypted},TRUE,'adiantada_escritorio_pendente',DATE '2022-01-01',{admin_member}
        FROM generate_series(1,500) g").insert().await?;
    let one = case_expenses::one(firm.id, oldest).await?;
    assert_eq!(one.description, "Despesa antiga");
    assert_eq!(one.incurred_on, "2020-01-01");
    let first_page = case_expenses::list(firm.id, admin.id, None, None, None, None, 1).await?;
    assert_eq!(first_page.items.len(), 100);
    assert_eq!(first_page.total, 501);
    assert_eq!(first_page.total_cents, "5010000");
    let last_page = case_expenses::list(firm.id, admin.id, None, None, None, None, 6).await?;
    assert_eq!(last_page.items.len(), 1);
    assert_eq!(last_page.items[0].id, oldest);
    add_receipt(firm.id, oldest).await?;
    let queue = case_expenses::list_unbilled_reimbursable(firm.id, client_id).await?;
    assert_eq!(queue.iter().map(|row| row.id).collect::<Vec<_>>(), vec![oldest]);
    let title = case_expenses::request_reimbursement(firm.id, &[oldest], "2027-05-10", admin_member, admin.id).await?;
    assert!(
        case_expenses::list_unbilled_reimbursable(firm.id, client_id)
            .await?
            .is_empty()
    );
    assert_eq!(
        case_expenses::one(firm.id, oldest).await?.reimbursement_title_id,
        Some(title)
    );
    Ok(())
}

#[laravel::test]
async fn update_and_cancel_recheck_finance_permission_after_locking_a_paid_expense(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, supervised, legal_case, admin_member, _) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2500,
            category_id,
            description: "Despesa paga",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-20"),
            payment_account_id: Some(account_id),
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let supervised_member = membership_id(firm.id, supervised.id).await?;
    let update_error = case_expenses::update(
        firm.id,
        expense_id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2500,
            category_id,
            description: "Tentativa sem permissão",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-20"),
            payment_account_id: None,
            created_by: supervised_member,
            audit_user_id: supervised.id,
        },
    )
    .await
    .unwrap_err();
    assert_eq!(update_error.status().as_u16(), 403);
    let cancel_error = case_expenses::cancel(
        firm.id,
        expense_id,
        "Tentativa sem permissão",
        supervised_member,
        supervised.id,
    )
    .await
    .unwrap_err();
    assert_eq!(cancel_error.status().as_u16(), 403);
    assert_eq!(
        query!("SELECT amount_cents,status FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .select_one_as::<(i64, String)>()
            .await?,
        Some((2500, "registrada".to_owned()))
    );
    Ok(())
}

#[laravel::test]
async fn reversed_standalone_and_title_linked_opposing_entries_leave_all_sums(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, client_id) = setup().await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let account_id = account(firm.id, &admin).await?;
    let standalone = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, standalone).await?;
    let standalone_entry = case_expenses::opponent_reimbursement(
        firm.id,
        standalone,
        account_id,
        3000,
        "2027-04-28",
        admin_member,
        admin.id,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        standalone_entry,
        "Correção do recebimento",
        admin_member,
        admin.id,
        "2027-04-29",
    )
    .await?;
    assert_eq!(
        case_expenses::one(firm.id, standalone).await?.opponent_reimbursed_cents,
        "0"
    );
    assert_eq!(
        case_expenses::list_unbilled_reimbursable(firm.id, client_id)
            .await?
            .iter()
            .find(|row| row.id == standalone)
            .unwrap()
            .amount_cents,
        "12345"
    );
    assert_eq!(query!("SELECT COALESCE(sum(CASE WHEN e.direction='entrada' THEN e.amount_cents ELSE -e.amount_cents END),0)::bigint FROM finance_entries e WHERE e.firm_id={firm.id} AND (e.id={standalone_entry} OR e.reverses_entry_id={standalone_entry})")
        .scalar::<i64>().await?,Some(0));

    let linked = expense(
        firm.id,
        &admin,
        legal_case.id,
        category_id,
        "adiantada_escritorio_pendente",
        true,
    )
    .await?;
    add_receipt(firm.id, linked).await?;
    let title_id =
        case_expenses::request_reimbursement(firm.id, &[linked], "2027-05-10", admin_member, admin.id).await?;
    let linked_entry =
        case_expenses::opponent_reimbursement(firm.id, linked, account_id, 3000, "2027-05-01", admin_member, admin.id)
            .await?;
    let settlement_id =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id={firm.id} AND entry_id={linked_entry}")
            .scalar::<i64>()
            .await?
            .unwrap();
    finance::undo_title_settlement(firm.id, settlement_id, admin_member, admin.id, "2027-05-02").await?;
    assert_eq!(query!("SELECT COALESCE(sum(a.amount_cents),0)::bigint FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id WHERE a.firm_id={firm.id} AND a.expense_id={linked} AND s.reversed_by_entry_id IS NULL")
        .scalar::<i64>().await?,Some(0));
    assert_eq!(
        query!("SELECT status FROM case_expenses WHERE firm_id={firm.id} AND id={linked}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("em_reembolso")
    );
    case_expenses::opponent_reimbursement(firm.id, linked, account_id, 3000, "2027-05-03", admin_member, admin.id)
        .await?;
    assert_eq!(query!("SELECT sum(firm_cents) FROM case_expense_opponent_reimbursements op WHERE op.firm_id={firm.id} AND op.expense_id={linked} AND op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=op.firm_id AND r.reverses_entry_id=op.firm_entry_id)")
        .scalar::<i64>().await?,Some(3000));
    assert_eq!(query!("SELECT sum(principal_cents) FROM finance_title_settlements WHERE firm_id={firm.id} AND title_id={title_id} AND reversed_by_entry_id IS NULL").scalar::<i64>().await?,Some(3000));
    Ok(())
}

#[laravel::test]
async fn paying_an_advanced_expense_records_competence_entry(_: Application) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2_500,
            category_id,
            description: "Custas pagas",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-02"),
            payment_account_id: Some(account_id),
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let row = query!("SELECT e.direction,e.amount_cents,e.occurred_on::text,e.competence_month::text,l.legal_case_id FROM finance_entries e JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id WHERE e.firm_id={firm.id} AND l.legal_case_id={legal_case.id}")
        .select_one_as::<(String,i64,String,String,i64)>().await?.unwrap();
    assert_eq!(
        row,
        (
            "saida".to_owned(),
            2_500,
            "2027-05-02".to_owned(),
            "2027-04-01".to_owned(),
            legal_case.id
        )
    );
    assert!(
        query!("SELECT EXISTS(SELECT 1 FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
    );
    Ok(())
}

#[laravel::test]
async fn editing_and_cancelling_a_paid_expense_preserves_append_only_ledger_history(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _, legal_case, admin_member, _) = setup().await?;
    let account_id = account(firm.id, &admin).await?;
    let category_id = category_id(firm.id, "custas_adiantadas").await?;
    let expense_id = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-20",
            amount_cents: 2_500,
            category_id,
            description: "Custas pagas",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-02"),
            payment_account_id: Some(account_id),
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let receipt_id = add_receipt(firm.id, expense_id).await?;
    let original_entry =
        query!("SELECT entry_id FROM case_expense_payment_links WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?
            .unwrap();
    case_expenses::update(
        firm.id,
        expense_id,
        case_expenses::NewExpense {
            legal_case_id: legal_case.id,
            incurred_on: "2027-04-21",
            amount_cents: 3_000,
            category_id,
            description: "Custas corrigidas",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-05-03"),
            payment_account_id: None,
            created_by: admin_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    assert!(query!("SELECT EXISTS(SELECT 1 FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id={original_entry})")
        .scalar::<bool>().await?.unwrap_or(false));
    assert_eq!(
        query!("SELECT amount_cents FROM finance_entries e JOIN case_expense_payment_links p ON p.firm_id=e.firm_id AND p.entry_id=e.id WHERE p.firm_id={firm.id} AND p.expense_id={expense_id} AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=e.firm_id AND r.reverses_entry_id=e.id)")
            .scalar::<i64>().await?,
        Some(3_000)
    );
    let second_receipt = add_receipt(firm.id, expense_id).await?;
    assert!(
        query!("DELETE FROM case_expense_receipts WHERE firm_id={firm.id} AND id={second_receipt}")
            .delete()
            .await
            .is_err()
    );
    case_expenses::cancel(firm.id, expense_id, "Despesa inválida", admin_member, admin.id).await?;
    assert!(!case_expenses::has_active_payment_entry(firm.id, expense_id).await?);
    let current_entry = query!("SELECT entry_id FROM case_expense_payment_links p WHERE p.firm_id={firm.id} AND p.expense_id={expense_id} ORDER BY entry_id DESC LIMIT 1")
        .scalar::<i64>().await?.unwrap();
    let reversal_description = query!(
        "SELECT e.description FROM finance_entries e WHERE e.firm_id={firm.id} AND e.reverses_entry_id={current_entry}"
    )
    .scalar::<Encrypted<String>>()
    .await?
    .unwrap();
    assert_eq!(reversal_description.as_str(), "Estorno de despesa");
    let cancellation_reason =
        query!("SELECT cancellation_reason_encrypted FROM case_expenses WHERE firm_id={firm.id} AND id={expense_id}")
            .scalar::<Encrypted<String>>()
            .await?
            .unwrap();
    assert_eq!(cancellation_reason.as_str(), "Despesa inválida");
    assert!(
        query!("DELETE FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .statement()
            .await
            .is_err()
    );
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND expense_id={expense_id}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert!(query!("TRUNCATE case_expense_receipts").statement().await.is_err());
    assert_eq!(
        query!("SELECT count(*) FROM finance_entries WHERE firm_id={firm.id} AND reverses_entry_id IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    Ok(())
}
