use super::{account, entry, foreign_firm, grant_permission, setup};
use crate::common::finance::{category, member_id};
use app::config::filesystems::CASE_EXPENSE_RECEIPTS_DISK;
use app::models::{Contact, Firm, LegalCase, User};
use app::services::{client_funds, finance, finance_books};
use laravel::db::query;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn accountant_csvs_escape_text_mask_sealed_cases_and_require_admin(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup().await?;
    let _disk = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let bank = account(firm.id, &admin, "Export account").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let case = create!(LegalCase::factory() { firm_id:firm.id,title:"Caso confidencial" }).await?;
    query!("UPDATE legal_cases SET is_sealed=true,case_number='0001234-56.2027.8.26.0000' WHERE firm_id={firm.id} AND id={case.id}").update().await?;
    let (original_entry, reversal_entry) =
        seed_sealed_entry_and_reversal(&firm, &admin, bank, revenue, case.id).await?;
    seed_sealed_title(&firm, &admin, revenue, case.id).await?;
    let ledger = assert_ledger_redacted(&firm, &admin, bank, original_entry, reversal_entry).await?;
    assert_titles_and_accounts_redacted(&firm, &admin, &ledger).await?;
    assert_all_exports_non_empty(&firm, &admin).await?;
    assert_foreign_entry_not_exported(&app, &firm, &admin).await?;
    assert_legacy_export(&app, &firm, &admin).await?;
    assert_export_permissions(&app, &firm, &admin, &collaborator).await
}

async fn seed_sealed_entry_and_reversal(
    firm: &Firm,
    admin: &User,
    bank: i64,
    revenue: i64,
    case_id: i64,
) -> laravel::Result<(i64, i64)> {
    let original_entry = entry(
        firm.id,
        admin,
        bank,
        revenue,
        "entrada",
        "2027-04-01",
        "2027-04-01",
        100,
        "=SUM(1,1)",
        None,
        Some(case_id),
    )
    .await?;
    let reversal_entry = finance::reverse_entry(
        firm.id,
        original_entry,
        "Reversão teste exportação",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-02",
    )
    .await?;
    Ok((original_entry, reversal_entry))
}

async fn seed_sealed_title(firm: &Firm, admin: &User, revenue: i64, case_id: i64) -> laravel::Result<()> {
    finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "receber",
            category_id: revenue,
            default_account_id: None,
            contact_id: None,
            legal_case_id: Some(case_id),
            description: "=TITLESECRET(1,1)",
            document_number: Some("DOC-SEALED"),
            issued_on: "2027-04-01",
            due_on: "2027-04-30",
            competence_month: "2027-04-01",
            amount_cents: 100,
            installments: 1,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

/// Returns the redacted ledger CSV so later exports can be cross-checked against it.
async fn assert_ledger_redacted(
    firm: &Firm,
    admin: &User,
    bank: i64,
    original_entry: i64,
    reversal_entry: i64,
) -> laravel::Result<String> {
    let ledger = finance_books::accountant_csv(firm.id, admin.id, "ledger", "2027-04", "2027-04").await?;
    assert!(ledger.contains("Processo restrito"));
    assert!(ledger.starts_with("id,conta_id,estorna_lancamento_id,"));
    let reversal_line = ledger
        .lines()
        .find(|line| line.starts_with(&format!("{reversal_entry},{bank},{original_entry},")))
        .unwrap();
    let original_entry_text = original_entry.to_string();
    assert_eq!(reversal_line.split(',').nth(2), Some(original_entry_text.as_str()));
    assert!(!ledger.contains("0001234-56"));
    assert!(!ledger.contains("=SUM"));
    assert_eq!(finance_books::csv_text("=1+1"), "\"'=1+1\"");
    Ok(ledger)
}

async fn assert_titles_and_accounts_redacted(firm: &Firm, admin: &User, ledger: &str) -> laravel::Result<()> {
    let titles = finance_books::accountant_csv(firm.id, admin.id, "titles", "2027-04", "2027-04").await?;
    assert!(titles.contains("Processo restrito"));
    assert!(!titles.contains("DOC-SEALED"));
    assert!(!titles.contains("=TITLESECRET"));
    let accounts = finance_books::accountant_csv(firm.id, admin.id, "accounts", "2027-04", "2027-04").await?;
    let ledger_fields = ledger.lines().nth(1).unwrap().split(',').collect::<Vec<_>>();
    let account_fields = accounts.lines().nth(1).unwrap().split(',').collect::<Vec<_>>();
    assert_eq!(ledger_fields[1], account_fields[0]);
    assert_eq!(account_fields[7], "100");
    assert_eq!(account_fields[8], "100");
    Ok(())
}

async fn assert_all_exports_non_empty(firm: &Firm, admin: &User) -> laravel::Result<()> {
    assert!(
        finance_books::accountant_csv(firm.id, admin.id, "budget_actual", "2027-04", "2027-04")
            .await?
            .starts_with("ano,base_reconhecimento,categoria,mes,")
    );
    for kind in [
        "accounts",
        "categories",
        "titles",
        "settlements",
        "invoices",
        "withholding",
        "expenses",
        "budget_actual",
        "third_party_subledger",
        "readme",
    ] {
        assert!(
            !finance_books::accountant_csv(firm.id, admin.id, kind, "2027-04", "2027-04")
                .await?
                .is_empty()
        );
    }
    Ok(())
}

async fn assert_foreign_entry_not_exported(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<()> {
    let (other, _) = foreign_firm(firm, admin).await?;
    let foreign_account = account(other, admin, "Foreign export account").await?;
    entry(
        other,
        admin,
        foreign_account,
        category(other, "honorarios_contratuais").await?,
        "entrada",
        "2027-04-02",
        "2027-04-01",
        999,
        "FOREIGN-FIRM-SECRET",
        None,
        None,
    )
    .await?;
    let response = app
        .get("/erp/financeiro/exportacao/arquivos/ledger?from=2027-04&until=2027-04")
        .acting_as(admin)
        .await;
    response
        .assert_ok()
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("cache-control", "private, no-store");
    assert!(!response.text().contains("FOREIGN-FIRM-SECRET"));
    let export_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.accountant_export.downloaded' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        export_audit,
        json!({"kind":"accountant_export","file":"ledger","from":"2027-04","until":"2027-04"})
    );
    Ok(())
}

async fn assert_legacy_export(app: &Application, firm: &Firm, admin: &User) -> laravel::Result<()> {
    let legacy_response = app
        .get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(admin)
        .await;
    legacy_response
        .assert_ok()
        .assert_header_contains("content-disposition", "attachment")
        .assert_header("cache-control", "private, no-store");
    let legacy_audit = query!("SELECT metadata FROM activity_log WHERE firm_id={firm.id} AND action='finance.accountant_export.downloaded' ORDER BY id DESC LIMIT 1")
        .scalar::<serde_json::Value>().await?.unwrap();
    assert_eq!(
        legacy_audit,
        json!({"kind":"accountant_export","file":"legacy_book","from":"2027-04","until":"2027-04"})
    );
    Ok(())
}

async fn assert_export_permissions(
    app: &Application,
    firm: &Firm,
    admin: &User,
    collaborator: &User,
) -> laravel::Result<()> {
    app.get("/erp/financeiro/exportacao").acting_as(admin).await.assert_ok();
    grant_permission(firm.id, collaborator.id, "finance.view").await?;
    app.get("/erp/financeiro/exportacao")
        .acting_as(collaborator)
        .await
        .assert_forbidden();
    app.get("/erp/financeiro/exportacao/arquivos/ledger?from=2027-04&until=2027-04")
        .acting_as(collaborator)
        .await
        .assert_forbidden();
    app.get("/erp/financeiro/livro-caixa.csv?from=2027-04&until=2027-04")
        .acting_as(collaborator)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn client_funds_are_a_separate_liability_and_masked_in_books_and_accountant_csv(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup().await?;
    let (client_id, case_id) = create_subledger_client_case(&firm).await?;
    let account_id = create_transitory_account(&firm, &admin).await?;
    receive_client_funds(&firm, &admin, client_id, case_id, account_id).await?;
    assert_liability_in_books(&firm, &collaborator).await?;
    assert_liability_hidden_from_autonomo(&firm, &collaborator).await?;
    assert_restricted_subledger_csv(&firm, &admin, &collaborator).await
}

async fn create_subledger_client_case(firm: &Firm) -> laravel::Result<(i64, i64)> {
    let client =
        create!(Contact::factory() { firm_id:firm.id,contact_type:"client",status:"active",name:"Cliente subledger" })
            .await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Caso subledger" }).await?;
    query!("UPDATE legal_cases SET is_sealed=true,strict_seal=true,case_number='0001234-56.2027.8.26.0000' WHERE firm_id={firm.id} AND id={legal_case.id}")
        .update()
        .await?;
    Ok((client.id, legal_case.id))
}

async fn create_transitory_account(firm: &Firm, admin: &User) -> laravel::Result<i64> {
    finance::create_account(
        firm.id,
        finance::NewAccount {
            kind: "transitoria_terceiros",
            name: "Transitória de clientes",
            bank_code: None,
            branch: None,
            account_number: None,
            opening_balance_cents: 0,
            opened_on: "2027-01-01",
            audit_user_id: admin.id,
        },
    )
    .await
}

async fn receive_client_funds(
    firm: &Firm,
    admin: &User,
    client_id: i64,
    case_id: i64,
    account_id: i64,
) -> laravel::Result<()> {
    client_funds::create_receipt(
        firm.id,
        client_funds::NewReceipt {
            contact_id: client_id,
            legal_case_id: Some(case_id),
            origin: "levantamento",
            gross_cents: 27_500,
            cleared_on: "2027-05-10",
            description: "Crédito de cliente",
            account_id,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    Ok(())
}

async fn assert_liability_in_books(firm: &Firm, collaborator: &User) -> laravel::Result<()> {
    let report = finance_books::books_report(firm.id, collaborator.id, "2027-05", "2027-05").await?;
    assert_eq!(report.third_party_subledger.len(), 1);
    let liability = &report.third_party_subledger[0];
    assert_eq!(liability.client_name, "Processo restrito");
    assert_eq!(liability.case_reference.as_deref(), Some("Processo restrito"));
    assert_eq!(liability.receipt_count, 1);
    assert_eq!(liability.balance_cents, "27500");
    assert!(
        report
            .cash_book
            .iter()
            .all(|row| row.category_code != "valores_terceiros")
    );
    assert!(report.cash_basis.is_empty());
    assert!(report.accrual_basis.is_empty());
    assert!(report.autonomo.is_empty());
    Ok(())
}

async fn assert_liability_hidden_from_autonomo(firm: &Firm, collaborator: &User) -> laravel::Result<()> {
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}")
        .update()
        .await?;
    let tax_report = finance_books::books_report(firm.id, collaborator.id, "2027-05", "2027-05").await?;
    assert!(tax_report.autonomo.iter().all(|row| row.total_cents != "27500"));
    assert!(
        tax_report
            .autonomo_year_summary
            .iter()
            .all(|row| row.total_cents != "27500")
    );
    Ok(())
}

async fn assert_restricted_subledger_csv(firm: &Firm, admin: &User, collaborator: &User) -> laravel::Result<()> {
    let restricted_csv =
        finance_books::accountant_csv(firm.id, collaborator.id, "third_party_subledger", "2027-05", "2027-05").await?;
    assert!(restricted_csv.starts_with("natureza,categoria,cliente,processo,recebimentos_abertos,saldo_centavos\r\n"));
    assert!(
        restricted_csv
            .contains("passivo_terceiros,valores_terceiros,\"Processo restrito\",\"Processo restrito\",1,27500"),
        "{restricted_csv}"
    );
    assert!(!restricted_csv.contains("Cliente subledger"));
    assert!(!restricted_csv.contains("0001234-56"));

    let admin_csv =
        finance_books::accountant_csv(firm.id, admin.id, "third_party_subledger", "2027-05", "2027-05").await?;
    assert!(admin_csv.contains("\"Cliente subledger\",\"Processo restrito\",1,27500"));
    assert!(!admin_csv.contains("0001234-56"));
    Ok(())
}
