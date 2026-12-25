//! What a typed withholding stands for (#485, ADR 0039): it depends on who pays, on who receives and on the date, and
//! it never changes in silence.

use super::contributions::mark_client_as_union_public_body;
use super::typed_withholding::{PAGE, Scene, message, scene, stored};
use super::*;
use crate::common::pdf::fake_renderer;
use app::services::finance_books;

/// Only who pays and who receives decide whether there is something to type.
#[laravel::test]
async fn an_amount_is_only_for_a_fee_that_has_a_federal_withholding(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    for (is_company, regime) in [(false, "lucro_presumido"), (true, "simples_nacional")] {
        set_parties(&s, is_company, "sociedade", regime).await?;
        assert_eq!(s.preview(draft).await?.typed_field, None);
        let refused = s.type_amount(draft, "0").await.expect_err("nothing to type");
        assert!(message(&refused).contains("não se aplica a esta fatura"));
    }

    // The client of an autonomous lawyer withholds IRPF and INSS, which ActaZ does not calculate either.
    set_parties(&s, true, "autonomo_pf", "carne_leao").await?;
    assert_eq!(s.preview(draft).await?.typed_field, Some("recibo"));
    s.type_amount(draft, "2.000,00").await?;
    s.emit(draft, "2027-01-20").await?;
    assert_eq!(stored(draft).await?, (0, 0, 0, Some(200_000), 800_000));
    let row = invoicing::invoices(s.firm_id).await?.remove(0);
    assert_eq!((row.irrf_cents, row.csll_cents), (None, None));
    Ok(())
}

async fn set_parties(s: &Scene, is_company: bool, legal_form: &str, regime: &str) -> laravel::Result<()> {
    query!("UPDATE contacts SET is_company={is_company} WHERE id={s.client_id}")
        .update()
        .await?;
    let recognition = if legal_form == "autonomo_pf" {
        "caixa"
    } else {
        "competencia"
    };
    query!("UPDATE firms SET legal_form={legal_form},tax_regime={regime},revenue_recognition={recognition} WHERE id={s.firm_id}")
        .update()
        .await?;
    Ok(())
}

/// A public body has its own rates. Before the new rules ActaZ shows the ordinary ones, after them its own (#479), and the
/// typed amount replaces both.
#[laravel::test]
async fn the_amount_of_a_public_body_replaces_irrf_and_csll(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    mark_client_as_union_public_body(s.firm_id, s.admin.id, s.client_id).await?;
    for (now, month, day, irrf) in [
        ("2027-01-20T15:00:00Z", "2027-01-01", "2027-01-20", "15000"),
        ("2027-06-05T15:00:00Z", "2027-06-01", "2027-06-05", "48000"),
    ] {
        app.travel_to(now.parse::<Timestamp>()?);
        let draft = s.draft(&[1_000_000], month).await?;
        let calculated = s.preview(draft).await?;
        assert_eq!(
            (calculated.irrf_cents.as_deref(), calculated.typed_field),
            (Some(irrf), Some("orgao_publico"))
        );
        s.type_amount(draft, "945,00").await?;
        let preview = s.preview(draft).await?;
        assert_eq!((preview.irrf_cents, preview.csll_cents), (None, None));
        assert_eq!(preview.net_cents.as_deref(), Some("905500"));
        s.emit(draft, day).await?;
        assert_eq!(stored(draft).await?, (0, 0, 0, Some(94_500), 905_500));
        assert_public_body_pdf(&app, &s, draft).await;
    }
    let report = finance_books::books_report(s.firm_id, s.admin.id, "2027-01", "2027-06").await?;
    assert_eq!(report.withholding.len(), 2);
    for row in report.withholding {
        assert_eq!(
            (row.irrf_cents, row.csll_cents, row.total_cents.as_str()),
            (None, None, "94500")
        );
    }
    Ok(())
}

async fn assert_public_body_pdf(app: &Application, s: &Scene, invoice: i64) {
    let renderer = fake_renderer(app);
    app.get(format!("{PAGE}/{invoice}/cliente.pdf"))
        .acting_as(&s.admin)
        .await
        .assert_ok();
    let html = &renderer.pages()[0].html;
    assert!(
        html.contains("Retido pelo órgão público (valor informado)") && html.contains("945,00"),
        "{html}"
    );
    assert!(!html.contains("IRRF retido") && !html.contains("CSLL retida"), "{html}");
}

/// From the first day of the new rules ActaZ calculates, so the typed amount has to go before the invoice is issued.
#[laravel::test]
async fn a_typed_amount_never_crosses_into_the_new_rules(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-02-01").await?;
    s.type_amount(draft, "465,00").await?;
    app.travel_to("2027-03-05T15:00:00Z".parse::<Timestamp>()?);
    let preview = s.preview(draft).await?;
    assert_eq!(
        preview.typed_field,
        Some("contribuicoes"),
        "the services are from before the new rules"
    );
    let refusal = preview.missing_answer.expect("refusal");
    assert!(
        refusal.contains("antes de 01/03/2027") && refusal.contains("data de emissão anterior a 01/03/2027"),
        "{refusal}"
    );
    let refused = s.emit(draft, "2027-03-05").await.expect_err("new rules");
    assert!(message(&refused).contains("antes de 01/03/2027"));

    // The same draft can still carry the date of an earlier day, or go without the amount.
    let march = s.draft(&[1_000_000], "2027-03-01").await?;
    assert_eq!(s.preview(march).await?.typed_field, None);
    s.emit(draft, "2027-02-28").await?;
    assert_eq!(stored(draft).await?, (15_000, 0, 0, Some(46_500), 938_500));
    s.type_amount(march, "1,00").await?;
    let refusal = s.preview(march).await?.missing_answer.expect("refusal");
    assert!(
        refusal.contains("apague") && !refusal.contains("data de emissão"),
        "{refusal}"
    );
    s.type_amount(march, "").await?;
    s.emit(march, "2027-03-05").await?;
    assert_eq!(stored(march).await?, (15_000, 10_000, 0, None, 975_000));
    Ok(())
}

async fn set_public_body(s: &Scene, public_body: bool) -> laravel::Result<()> {
    if public_body {
        return mark_client_as_union_public_body(s.firm_id, s.admin.id, s.client_id).await;
    }
    query!("UPDATE finance_contact_documents SET public_body_level='0' WHERE firm_id={s.firm_id} AND contact_id={s.client_id}")
        .update()
        .await?;
    Ok(())
}

async fn stored_kind(invoice: i64) -> laravel::Result<Option<String>> {
    Ok(query!("SELECT typed_withheld_kind FROM invoices WHERE id={invoice}")
        .scalar::<Option<String>>()
        .await?
        .flatten())
}

/// The amount was typed for one kind of client. When the client becomes another kind, the same cents would stand for
/// other taxes, so a person has to look at them again.
#[laravel::test]
async fn an_amount_for_another_kind_of_client_must_be_confirmed(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    for (public_body, before, after, result) in [
        (true, "contribuicoes", "orgao_publico", (0, 0, 0, Some(46_500), 953_500)),
        (
            false,
            "orgao_publico",
            "contribuicoes",
            (15_000, 0, 0, Some(46_500), 938_500),
        ),
    ] {
        set_public_body(&s, !public_body).await?;
        let draft = s.draft(&[1_000_000], "2027-01-01").await?;
        s.type_amount(draft, "465,00").await?;
        assert_eq!(stored_kind(draft).await?.as_deref(), Some(before));

        set_public_body(&s, public_body).await?;
        let preview = s.preview(draft).await?;
        assert_eq!((preview.typed_field, preview.net_cents), (Some(after), None));
        let refusal = preview.missing_answer.expect("refusal");
        assert!(
            refusal.contains("Confira o valor no rascunho e salve de novo, ou apague"),
            "{refusal}"
        );
        let refused = s.emit(draft, "2027-01-20").await.expect_err("another kind");
        assert!(message(&refused).contains("O cliente ou o escritório mudou"));

        // Saving the same amount again is the answer.
        s.type_amount(draft, "465,00").await?;
        s.emit(draft, "2027-01-20").await?;
        assert_eq!(stored(draft).await?, result);
        assert_eq!(stored_kind(draft).await?.as_deref(), Some(after));
    }
    Ok(())
}

/// The page still says PIS, COFINS e CSLL, but the client became a public body in the meantime.
#[laravel::test]
async fn a_page_out_of_date_does_not_change_what_the_amount_stands_for(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    set_public_body(&s, true).await?;
    let save = |kind: &'static str| {
        app.patch(format!("{PAGE}/{draft}/retencao-digitada"))
            .acting_as(&s.admin)
            .form([("typed_withheld_brl", "465,00"), ("typed_withheld_kind", kind)])
    };
    save("contribuicoes").await.assert_invalid(&["typed_withheld_brl"]);
    assert_eq!(stored_kind(draft).await?, None);
    save("orgao_publico").await.assert_redirect();
    assert_eq!(stored_kind(draft).await?.as_deref(), Some("orgao_publico"));
    Ok(())
}

/// An individual withholds nothing, so the amount of the company that the client was before can only be erased.
#[laravel::test]
async fn an_amount_that_nobody_withholds_any_more_must_be_erased(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    s.type_amount(draft, "465,00").await?;
    set_parties(&s, false, "sociedade", "lucro_presumido").await?;
    let preview = s.preview(draft).await?;
    assert_eq!(preview.typed_field, Some("nao_se_aplica"));
    assert!(preview.missing_answer.expect("refusal").contains("Apague o valor"));
    let refused = s.emit(draft, "2027-01-20").await.expect_err("does not apply");
    assert!(message(&refused).contains("não se aplica a esta fatura"));
    s.type_amount(draft, "").await?;
    s.emit(draft, "2027-01-20").await?;
    assert_eq!(stored(draft).await?, (0, 0, 0, None, 1_000_000));
    assert_eq!(stored_kind(draft).await?, None);
    Ok(())
}

/// The new rules change nothing for an autonomous lawyer: the client still withholds IRPF and INSS. The receipt keeps
/// its words after the lawyer opens a firm.
#[laravel::test]
async fn a_receipt_keeps_its_amount_and_its_words(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    set_parties(&s, true, "autonomo_pf", "carne_leao").await?;
    app.travel_to("2027-06-05T15:00:00Z".parse::<Timestamp>()?);
    let draft = s.draft(&[1_000_000], "2027-06-01").await?;
    s.type_amount(draft, "2.000,00").await?;
    assert_eq!(s.preview(draft).await?.net_cents.as_deref(), Some("800000"));
    s.emit(draft, "2027-06-05").await?;
    assert_eq!(stored(draft).await?, (0, 0, 0, Some(200_000), 800_000));

    set_parties(&s, true, "sociedade", "lucro_presumido").await?;
    let path = format!("{PAGE}/{draft}/cliente");
    let page = app.get(&path).acting_as(&s.admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("invoice.typed_withheld_kind").unwrap(), "recibo");
    let renderer = fake_renderer(&app);
    app.get(format!("{path}.pdf")).acting_as(&s.admin).await.assert_ok();
    let html = &renderer.pages()[0].html;
    assert!(html.contains("IRPF e INSS retidos (valor informado)"), "{html}");
    assert!(!html.contains("órgão público"), "{html}");
    Ok(())
}

/// Reimbursements are paid in full beside the fee, and they are no room for a higher withholding.
#[laravel::test]
async fn expenses_stay_outside_the_typed_amount(app: Application) -> laravel::Result<()> {
    let _receipts = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let s = scene(&app).await?;
    let entry = approved_entry(s.firm_id, s.admin.id, s.case_id, 1_000_000).await?;
    let expense = reimbursable_expense(s.firm_id, s.admin.id, s.case_id, 25_000).await?;
    add_expense_receipt(s.firm_id, expense).await?;
    let (firm, client, admin) = (s.firm_id, s.client_id, s.admin.id);
    let draft = invoicing::create_draft_with_expenses(
        firm,
        client,
        &[entry],
        &[expense],
        "2027-01-01",
        false,
        None,
        None,
        admin,
    )
    .await?;
    let refused = s
        .type_amount(draft, "9.850,00")
        .await
        .expect_err("nothing left of the fee");
    assert!(message(&refused).contains("menor que os honorários"));
    s.type_amount(draft, "465,00").await?;
    s.emit(draft, "2027-01-20").await?;
    assert_eq!(stored(draft).await?, (15_000, 0, 0, Some(46_500), 963_500));
    let titles = query!(
        "SELECT f.amount_cents,e.amount_cents FROM invoices i JOIN finance_titles f ON f.id=i.receivable_title_id
         JOIN finance_titles e ON e.id=i.expense_receivable_title_id WHERE i.id={draft}"
    )
    .select_one_as::<(i64, i64)>()
    .await?;
    assert_eq!(titles, Some((938_500, 25_000)));
    Ok(())
}

/// The net amount of a draft does not have the typed amount yet, so the CSV does not show the two side by side.
#[laravel::test]
async fn the_csv_of_the_list_leaves_a_draft_without_the_typed_amount(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    s.type_amount(draft, "465,00").await?;
    let rows = async || {
        app.get(format!("{PAGE}.csv"))
            .acting_as(&s.admin)
            .await
            .assert_ok()
            .text()
    };
    let csv = rows().await;
    assert!(
        csv.contains("\"rascunho\"") && !csv.contains("46500") && csv.trim_end().ends_with(",\"\",,,"),
        "{csv}"
    );
    s.emit(draft, "2027-01-20").await?;
    let csv = rows().await;
    assert!(csv.contains(",46500,aberta,"), "{csv}");
    Ok(())
}
