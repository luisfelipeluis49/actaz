use super::*;
use crate::common::finance::{as_old_invoice, category};
use crate::common::pdf::fake_renderer;

/// What the client reads about withheld contributions, on the page and in the PDF: the CSLL, the old single amount, or
/// that they were not calculated.
#[laravel::test]
async fn the_client_reads_which_contributions_were_calculated(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let [new, early, old] = three_invoices(&firm, &admin, &client, &case).await?;
    let not_calculated = "não está calculada nesta fatura";
    for (invoice, csll, shown, absent) in [
        (new, json!("10000"), ["CSLL retida (1%)", "9.750,00"], not_calculated),
        (early, json!(null), [not_calculated, "9.850,00"], "CSLL retida"),
        (
            old,
            json!("0"),
            ["PIS, COFINS e CSLL retidos (4,65%)", "9.385,00"],
            "CSLL retida (1%)",
        ),
    ] {
        let (page_csll, html) = client_page_and_pdf(&app, &admin, invoice).await;
        assert_eq!(page_csll, csll);
        assert!(
            shown.iter().all(|text| html.contains(text)) && !html.contains(absent),
            "{html}"
        );
    }
    Ok(())
}

/// The CSLL that the client's page receives, and the HTML of its PDF.
async fn client_page_and_pdf(app: &Application, admin: &User, invoice: i64) -> (Value, String) {
    let path = format!("/erp/financeiro/faturamento/{invoice}/cliente");
    let page = app.get(&path).acting_as(admin).await.assert_ok().assert_inertia();
    let csll = page.prop("invoice.csll_cents").unwrap().clone();
    let renderer = fake_renderer(app);
    app.get(format!("{path}.pdf")).acting_as(admin).await.assert_ok();
    (csll, renderer.pages().remove(0).html)
}

/// Invoices of R$ 10,000.00 to a company: under the new rules, from before they start, and as the old rules stored it.
async fn three_invoices(firm: &Firm, admin: &User, client: &Contact, case: &LegalCase) -> laravel::Result<[i64; 3]> {
    query!("UPDATE contacts SET is_company=true WHERE id={client.id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let category = category(firm.id, "honorarios_contratuais").await?;
    let mut issued = Vec::new();
    for (month, day) in [
        ("2027-06-01", "2027-06-02"),
        ("2026-12-01", "2026-12-20"),
        ("2026-12-01", "2026-12-21"),
    ] {
        let (invoice, ..) =
            issue_invoice(firm.id, admin.id, client.id, case.id, category, month, day, 1_000_000).await?;
        issued.push(invoice);
    }
    let [new, early, old] = issued[..] else {
        panic!("three invoices were issued")
    };
    as_old_invoice(firm.id, old).await?;
    Ok([new, early, old])
}
