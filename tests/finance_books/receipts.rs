use super::{account, foreign_firm, grant_permission, setup, stored_receipt};
use crate::common::finance::{category, member_id};
use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{case_expenses, invoicing};
use laravel::db::query;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[laravel::test]
async fn reimbursement_and_billing_extend_receipt_deletion_cutoff(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        status: "active",
        name: "Cliente com comprovantes retidos",
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        contact_id: Some(client.id),
        title: "Caso com comprovantes retidos",
    })
    .await?;
    let member_id = member_id(firm.id, admin.id).await?;
    let expense_category = category(firm.id, "custas_adiantadas").await?;
    let reimbursement_receipt =
        reimbursed_expense_receipt(&firm, &admin, legal_case.id, member_id, expense_category).await?;
    assert_receipt_blocked_and_kept(&firm, &admin, reimbursement_receipt).await?;
    let (billing_expense, billing_receipt) =
        billable_expense_receipt(&firm, &admin, legal_case.id, member_id, expense_category).await?;
    bill_expense(&firm, &admin, client.id, billing_expense).await?;
    assert_receipt_blocked_and_kept(&firm, &admin, billing_receipt).await?;
    Ok(())
}

async fn reimbursed_expense_receipt(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    member_id: i64,
    expense_category: i64,
) -> laravel::Result<i64> {
    let reimbursement_expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2015-01-01",
            amount_cents: 1000,
            category_id: expense_category,
            description: "Despesa reembolsada",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let reimbursement_receipt = stored_receipt(firm.id, reimbursement_expense, 100_000).await?;
    let bank = account(firm.id, admin, "Conta de reembolso-retencao").await?;
    case_expenses::opponent_reimbursement(
        firm.id,
        reimbursement_expense,
        bank,
        1000,
        "2027-05-01",
        member_id,
        admin.id,
    )
    .await?;
    Ok(reimbursement_receipt)
}

async fn assert_receipt_blocked_and_kept(firm: &Firm, admin: &User, receipt_id: i64) -> laravel::Result<()> {
    let error = case_expenses::delete_receipt(firm.id, receipt_id, admin.id)
        .await
        .unwrap_err();
    assert_eq!(error.status(), 422);
    assert_eq!(
        query!("SELECT count(*) FROM case_expense_receipts WHERE firm_id={firm.id} AND id={receipt_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

async fn billable_expense_receipt(
    firm: &Firm,
    admin: &User,
    case_id: i64,
    member_id: i64,
    expense_category: i64,
) -> laravel::Result<(i64, i64)> {
    let billing_expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2015-01-02",
            amount_cents: 2000,
            category_id: expense_category,
            description: "Despesa faturada",
            supplier: None,
            reimbursable: true,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2015-01-02"),
            payment_account_id: None,
            created_by: member_id,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let billing_receipt = stored_receipt(firm.id, billing_expense, 100_000).await?;
    Ok((billing_expense, billing_receipt))
}

async fn bill_expense(firm: &Firm, admin: &User, client_id: i64, billing_expense: i64) -> laravel::Result<()> {
    let draft = invoicing::create_draft_with_expenses(
        firm.id,
        client_id,
        &[],
        &[billing_expense],
        "2027-05-01",
        false,
        None,
        None,
        admin.id,
    )
    .await?;
    invoicing::emit(
        firm.id,
        draft,
        category(firm.id, "honorarios_contratuais").await?,
        "2027-12-31",
        "2027-05-02",
        admin.id,
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn receipt_deletion_blocks_paid_evidence_and_hides_sealed_or_foreign_cases(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup().await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let client =
        create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente recibo" })
            .await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Caso visível" }).await?;
    let bank = account(firm.id, &admin, "Conta paga").await?;
    assert_paid_receipt_undeletable(&firm, &admin, legal_case.id, bank).await?;
    assert_sealed_receipt_hidden(&app, &firm, &admin, &collaborator).await?;
    assert_foreign_receipt_hidden(&app, &firm, &admin).await?;
    Ok(())
}

async fn assert_paid_receipt_undeletable(firm: &Firm, admin: &User, case_id: i64, bank: i64) -> laravel::Result<()> {
    let expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: case_id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa paga",
            supplier: None,
            reimbursable: false,
            funding_state: "adiantada_escritorio_pendente",
            paid_on: Some("2027-04-01"),
            payment_account_id: Some(bank),
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let paid_receipt = stored_receipt(firm.id, expense, 0).await?;
    assert!(
        case_expenses::delete_receipt(firm.id, paid_receipt, admin.id)
            .await
            .is_err()
    );
    Ok(())
}

async fn assert_sealed_receipt_hidden(
    app: &Application,
    firm: &Firm,
    admin: &User,
    collaborator: &User,
) -> laravel::Result<()> {
    let hidden_case = create!(LegalCase::factory() { firm_id:firm.id,title:"Caso sigiloso" }).await?;
    query!("UPDATE legal_cases SET is_sealed=true,strict_seal=true WHERE firm_id={firm.id} AND id={hidden_case.id}")
        .update()
        .await?;
    let hidden_expense = case_expenses::create(
        firm.id,
        case_expenses::NewExpense {
            legal_case_id: hidden_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(firm.id, "custas_adiantadas").await?,
            description: "Despesa restrita",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let hidden_receipt = stored_receipt(firm.id, hidden_expense, 0).await?;
    grant_permission(firm.id, collaborator.id, "finance.manage").await?;
    app.delete(format!("/erp/financeiro/comprovantes/{hidden_receipt}"))
        .acting_as(collaborator)
        .await
        .assert_not_found();
    Ok(())
}

async fn assert_foreign_receipt_hidden(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<()> {
    let (other, other_member) = foreign_firm(firm, admin).await?;
    let other_client =
        create!(Contact::factory() { firm_id:other,contact_type:"client",status:"active",name:"Cliente externo" })
            .await?;
    let other_case =
        create!(LegalCase::factory() { firm_id:other,contact_id:Some(other_client.id),title:"Outro escritório" })
            .await?;
    let foreign_expense = case_expenses::create(
        other,
        case_expenses::NewExpense {
            legal_case_id: other_case.id,
            incurred_on: "2027-04-01",
            amount_cents: 1000,
            category_id: category(other, "custas_adiantadas").await?,
            description: "Outra despesa",
            supplier: None,
            reimbursable: false,
            funding_state: "paga_pelo_cliente",
            paid_on: None,
            payment_account_id: None,
            created_by: other_member,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let foreign_receipt = stored_receipt(other, foreign_expense, 0).await?;
    app.delete(format!("/erp/financeiro/comprovantes/{foreign_receipt}"))
        .acting_as(admin)
        .await
        .assert_not_found();
    Ok(())
}
