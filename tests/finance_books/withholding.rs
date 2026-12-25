use super::{issue_invoice, reports::lucro_presumido_client_case, setup};
use crate::common::finance::{category, member_id};
use app::services::{finance_books, nfse, payments};
use laravel::db::query;
use laravel::testing::prelude::*;

/// An invoice whose contributions were not calculated is listed as such, in the books and in the file.
#[laravel::test]
async fn the_books_say_which_invoices_have_no_calculated_contributions(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let (client_id, case_id) = lucro_presumido_client_case(&firm, "Pagador PJ", "Livro fiscal").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    issue_invoice(firm.id, &admin, client_id, case_id, revenue, "2027-06-05", 1_000_000).await?;
    // Nothing at all is withheld from R$ 500,00, and it still has to be listed.
    issue_invoice(firm.id, &admin, client_id, case_id, revenue, "2026-12-05", 50_000).await?;
    let report = finance_books::books_report(firm.id, admin.id, "2026-12", "2027-06").await?;
    let listed: Vec<_> = report
        .withholding
        .iter()
        .map(|row| (row.csll_cents.as_deref(), row.total_cents.as_str()))
        .collect();
    assert_eq!(listed, [(None, "0"), (Some("10000"), "25000")]);
    let totals: Vec<_> = report.withholding_totals.iter().map(|row| row.not_calculated).collect();
    assert_eq!(totals, [1, 0]);

    let csv = finance_books::accountant_csv(firm.id, admin.id, "withholding", "2026-12", "2027-06").await?;
    let lines: Vec<_> = csv.trim_end().lines().collect();
    assert!(
        lines[0].ends_with("bruto_centavos,irrf_centavos,csll_centavos,csrf_centavos,iss_centavos,liquido_centavos,tributos_federais_retidos_digitados_centavos")
    );
    assert!(lines[1].ends_with(",50000,0,,0,0,50000,"), "{csv}");
    assert!(lines[2].ends_with(",1000000,15000,10000,0,0,975000,"), "{csv}");
    Ok(())
}

/// The books and the accountant's file have the amounts of the rule of a public body (#479).
#[laravel::test]
async fn the_books_carry_what_a_public_body_withheld(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let (client_id, case_id) = lucro_presumido_client_case(&firm, "Autarquia Pagadora", "Consultoria").await?;
    let member = member_id(firm.id, admin.id).await?;
    payments::save_payer_document(firm.id, client_id, "cnpj", "99999999000191", member, admin.id).await?;
    let mut details = nfse::ClientDetails::default();
    details.set_payer(Some("1"), None)?;
    nfse::save_client_details(firm.id, client_id, admin.id, details).await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    issue_invoice(firm.id, &admin, client_id, case_id, revenue, "2027-06-05", 1_000_000).await?;

    let report = finance_books::books_report(firm.id, admin.id, "2027-06", "2027-06").await?;
    let row = &report.withholding[0];
    assert_eq!(
        (
            row.irrf_cents.as_deref(),
            row.csll_cents.as_deref(),
            row.total_cents.as_str()
        ),
        (Some("48000"), Some("10000"), "58000")
    );
    assert_eq!(report.withholding_totals[0].total_cents, "58000");
    let csv = finance_books::accountant_csv(firm.id, admin.id, "withholding", "2027-06", "2027-06").await?;
    assert!(csv.trim_end().ends_with(",1000000,48000,10000,0,0,942000,"), "{csv}");
    Ok(())
}

/// The Domicílio may watch a branch, so its CNPJ is shown only for a client without a document (ADR 0096).
#[laravel::test]
async fn the_document_of_the_client_wins_over_the_one_of_the_domicilio(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let (client_id, case_id) = lucro_presumido_client_case(&firm, "Pagador PJ", "Consultoria").await?;
    query!(
        "INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj)
         VALUES ({firm.id}, {client_id}, 'Pagador PJ', '12345678000195')"
    )
    .insert()
    .await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    issue_invoice(firm.id, &admin, client_id, case_id, revenue, "2027-06-05", 1_000_000).await?;
    let shown = async || {
        let report = finance_books::books_report(firm.id, admin.id, "2027-06", "2027-06").await?;
        let row = report.withholding[0].payer_document_masked.clone();
        assert_eq!(report.withholding_totals[0].payer_document_masked, row);
        Ok::<_, laravel::Error>(row)
    };
    assert_eq!(shown().await?, "••••0195");
    let member = member_id(firm.id, admin.id).await?;
    payments::save_payer_document(firm.id, client_id, "cnpj", "11222333000181", member, admin.id).await?;
    assert_eq!(shown().await?, "••••0181");
    Ok(())
}

/// One value that no key opens does not stop the report.
#[laravel::test]
async fn an_unreadable_number_is_listed_as_not_informed(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup().await?;
    let (client_id, case_id) = lucro_presumido_client_case(&firm, "Pagador PJ", "Consultoria").await?;
    let revenue = category(firm.id, "honorarios_contratuais").await?;
    issue_invoice(firm.id, &admin, client_id, case_id, revenue, "2027-06-05", 1_000_000).await?;
    let member = member_id(firm.id, admin.id).await?;
    payments::save_payer_document(firm.id, client_id, "cnpj", "11222333000181", member, admin.id).await?;
    query!("UPDATE finance_contact_documents SET document_encrypted = 'ilegível' WHERE contact_id = {client_id}")
        .update()
        .await?;
    let report = finance_books::books_report(firm.id, admin.id, "2027-06", "2027-06").await?;
    assert_eq!(report.withholding[0].payer_document_masked, "não informado");
    assert_eq!(report.withholding_totals[0].payer_document_masked, "não informado");
    Ok(())
}
