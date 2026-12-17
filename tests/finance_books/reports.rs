use super::{account, entry, foreign_firm, grant_permission, issue_invoice, setup};
use crate::common::finance::{category, member_id};
use app::models::{Contact, LegalCase};
use app::services::{finance, finance_books, invoicing};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn withholding_report_matches_issued_invoice_and_omits_cancelled_invoice(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let client = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Pagador PJ" }).await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Livro fiscal" }).await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let first = issue_invoice(
        firm.id,
        &admin,
        client.id,
        legal_case.id,
        revenue,
        "2027-03-05",
        1_000_000,
    )
    .await?;
    let second = issue_invoice(
        firm.id,
        &admin,
        client.id,
        legal_case.id,
        revenue,
        "2027-03-08",
        500_000,
    )
    .await?;
    let cancelled = issue_invoice(
        firm.id,
        &admin,
        client.id,
        legal_case.id,
        revenue,
        "2027-03-12",
        1_000_000,
    )
    .await?;
    invoicing::cancel(firm.id, cancelled, "Cancelada em teste", admin.id).await?;
    let report = finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03").await?;
    assert_eq!(report.withholding.len(), 2);
    assert_eq!(report.withholding_totals.len(), 1);
    let invoice = query!("SELECT invoice_number,irrf_cents+csrf_cents+iss_cents AS total FROM invoices WHERE firm_id={firm.id} AND id={first}")
        .select_one_as::<(String,i64)>().await?.unwrap();
    assert_eq!(report.withholding[0].invoice_number, invoice.0);
    assert_eq!(report.withholding[0].total_cents, invoice.1.to_string());
    assert!(
        report
            .withholding
            .iter()
            .all(|row| row.payer_id == client.id && row.payer_document_masked == "não informado")
    );
    let invoice_totals: i64 = query!(
        "SELECT sum(irrf_cents+csrf_cents+iss_cents) FROM invoices WHERE firm_id={firm.id} AND id IN ({first},{second})"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    assert_eq!(report.withholding_totals[0].total_cents, invoice_totals.to_string());
    Ok(())
}

#[laravel::test]
async fn accrual_books_include_unpaid_invoices_and_payables_without_settlement_movements(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let client = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Cliente competência" }).await?;
    let legal_case =
        create!(LegalCase::factory() { firm_id:firm.id,contact_id:Some(client.id),title:"Competência" }).await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let invoice_id = issue_invoice(firm.id, &admin, client.id, legal_case.id, revenue, "2027-02-10", 50_000).await?;
    let invoice = query!(
        "SELECT receivable_title_id,net_cents,gross_cents FROM invoices WHERE firm_id={firm.id} AND id={invoice_id}"
    )
    .select_one_as::<(i64, i64, i64)>()
    .await?
    .unwrap();
    let payable = finance::create_titles(
        firm.id,
        finance::NewTitle {
            kind: "pagar",
            category_id: category(firm.id, "software").await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: None,
            description: "Serviço a pagar",
            document_number: Some("PAY-1"),
            issued_on: "2027-02-12",
            due_on: "2027-03-01",
            competence_month: "2027-02-01",
            amount_cents: 30_000,
            installments: 1,
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?
    .remove(0);
    let before = finance_books::books_report(firm.id, admin.id, "2027-02", "2027-02").await?;
    assert!(before.cash_basis.is_empty());
    assert_eq!(
        before
            .accrual_basis
            .iter()
            .find(|row| row.direction == "entrada")
            .unwrap()
            .total_cents,
        invoice.2.to_string()
    );
    assert_eq!(
        before
            .accrual_basis
            .iter()
            .find(|row| row.direction == "saida")
            .unwrap()
            .total_cents,
        "30000"
    );
    assert_eq!(
        query!("SELECT status FROM finance_titles WHERE firm_id={firm.id} AND id={payable}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("aberto")
    );

    let bank = account(firm.id, &admin, "Baixa de competência").await?;
    finance::settle_title(
        firm.id,
        invoice.0,
        finance::NewSettlement {
            account_id: bank,
            principal_cents: invoice.1,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: "2027-03-15",
            created_by: member_id(firm.id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?;
    let after = finance_books::books_report(firm.id, admin.id, "2027-02", "2027-02").await?;
    assert_eq!(
        before
            .accrual_basis
            .iter()
            .map(|row| (&row.month, &row.direction, &row.total_cents))
            .collect::<Vec<_>>(),
        after
            .accrual_basis
            .iter()
            .map(|row| (&row.month, &row.direction, &row.total_cents))
            .collect::<Vec<_>>()
    );
    assert!(
        finance_books::books_report(firm.id, admin.id, "2027-03", "2027-03")
            .await?
            .cash_basis
            .iter()
            .any(|row| row.direction == "entrada")
    );
    Ok(())
}

#[laravel::test]
async fn autonomo_book_splits_pf_pj_and_excludes_personal_spending(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    query!("UPDATE firms SET legal_form='autonomo_pf',tax_regime='carne_leao',revenue_recognition='caixa' WHERE id={firm.id}").update().await?;
    let person = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:false,status:"active",name:"Pagador PF" }).await?;
    let company = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:true,status:"active",name:"Pagador PJ" }).await?;
    let no_document = create!(Contact::factory() { firm_id:firm.id,contact_type:"client",is_company:false,status:"active",name:"Pagador sem documento" }).await?;
    finance_books::update_client_retention(firm.id, person.id, None, Some("12345678901"), admin.id).await?;
    finance_books::update_client_retention(firm.id, company.id, None, Some("12345678000199"), admin.id).await?;
    let bank = account(firm.id, &admin, "Caixa PF").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    let expense_category = category(firm.id, "software").await?;
    let personal_category = category(firm.id, "despesa_pessoal").await?;
    let pf_receipt = entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-03",
        "2027-04-01",
        20_000,
        "Receita PF",
        Some(person.id),
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-04",
        "2027-04-01",
        30_000,
        "Receita PJ",
        Some(company.id),
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-07",
        "2027-04-01",
        12_000,
        "Receita sem vínculo",
        None,
        None,
    )
    .await?;
    entry(
        firm.id,
        &admin,
        bank,
        revenue,
        "entrada",
        "2027-04-08",
        "2027-04-01",
        13_000,
        "Receita sem documento",
        Some(no_document.id),
        None,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        pf_receipt,
        "Estorno de recebimento PF",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-09",
    )
    .await?;
    let practice_expense = entry(
        firm.id,
        &admin,
        bank,
        expense_category,
        "saida",
        "2027-04-05",
        "2027-04-01",
        5_000,
        "Despesa de prática",
        None,
        None,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        practice_expense,
        "Estorno de despesa profissional",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-10",
    )
    .await?;
    let personal_entry = entry(
        firm.id,
        &admin,
        bank,
        personal_category,
        "saida",
        "2027-04-06",
        "2027-04-01",
        9_999,
        "Despesa pessoal",
        None,
        None,
    )
    .await?;
    finance::reverse_entry(
        firm.id,
        personal_entry,
        "Estorno de despesa pessoal",
        member_id(firm.id, admin.id).await?,
        admin.id,
        "2027-04-11",
    )
    .await?;
    let report = finance_books::books_report(firm.id, admin.id, "2027-04", "2027-04").await?;
    assert_eq!(report.recognition, "caixa");
    assert!(report.cash_basis.is_empty());
    assert!(report.accrual_basis.is_empty());
    assert_eq!(report.personal_expenses_cents, "0");
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "PF" && row.total_cents == "20000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "PF" && row.direction == "saida" && row.total_cents == "-20000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "PJ" && row.total_cents == "30000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.direction == "saida" && row.total_cents == "5000")
    );
    assert!(
        report
            .autonomo
            .iter()
            .any(|row| row.payer_type == "—" && row.direction == "entrada" && row.total_cents == "-5000")
    );
    assert!(
        report.autonomo.iter().any(|row| row.payer_type == "Não classificado"
            && row.direction == "entrada"
            && row.total_cents == "25000")
    );
    assert!(report.autonomo.iter().all(|row| row.total_cents != "9999"));
    assert!(report.autonomo_year_summary.iter().any(|row| row.month == "2027"));
    Ok(())
}

#[laravel::test]
async fn budget_ids_are_firm_scoped_and_finance_permissions_are_enforced(app: Application) -> laravel::Result<()> {
    let (firm, admin, collaborator) = setup().await?;
    let (other, other_member) = foreign_firm(&firm, &admin).await?;
    let foreign_category = category(other, "aluguel").await?;
    let foreign_budget =
        finance_books::save_budget(other, 2027, &[(foreign_category, 1, 50)], other_member, admin.id).await?;
    let foreign_line =
        query!("SELECT id FROM finance_budget_lines WHERE firm_id={other} AND budget_id={foreign_budget}")
            .scalar::<i64>()
            .await?
            .unwrap();
    let local_category = category(firm.id, "aluguel").await?;
    let local_budget = finance_books::save_budget(
        firm.id,
        2027,
        &[(local_category, 1, 50)],
        member_id(firm.id, admin.id).await?,
        admin.id,
    )
    .await?;
    app.get(format!("/erp/financeiro/orcamento?id={foreign_budget}"))
        .acting_as(&admin)
        .await
        .assert_not_found();
    app.post("/erp/financeiro/orcamento").acting_as(&admin).json(json!({"budget_id":local_budget,"year":2027,"lines":[{"line_id":foreign_line,"category_id":local_category,"month":1,"planned_cents":"50"}]})).await.assert_not_found();
    app.post("/erp/financeiro/orcamento").acting_as(&admin).json(json!({"budget_id":local_budget,"year":2027,"lines":[{"category_id":foreign_category,"month":1,"planned_cents":"50"}]})).await.assert_not_found();
    app.get("/erp/financeiro/orcamento")
        .acting_as(&collaborator)
        .await
        .assert_forbidden();
    grant_permission(firm.id, collaborator.id, "finance.view").await?;
    app.get("/erp/financeiro/orcamento")
        .acting_as(&collaborator)
        .await
        .assert_ok();
    app.post("/erp/financeiro/orcamento")
        .acting_as(&collaborator)
        .json(json!({"year":2027,"lines":[]}))
        .await
        .assert_forbidden();
    app.post("/erp/financeiro/orcamento/copias")
        .acting_as(&collaborator)
        .json(json!({"from_year":2027,"to_year":2028,"adjustment_bps":0}))
        .await
        .assert_forbidden();
    Ok(())
}
