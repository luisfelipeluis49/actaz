use super::*;
use crate::common::finance::{as_old_invoice, category, member_id};
use crate::common::pdf::fake_renderer;

/// What the client reads about withheld contributions, on the page and in the PDF: the CSLL, the old single amount, or
/// that they were not calculated.
#[laravel::test]
async fn the_client_reads_which_contributions_were_calculated(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let [new, early, old] = three_invoices(&firm, &admin, &client, &case).await?;
    let not_calculated = "PIS, COFINS e CSLL não foram descontados";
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
    query!("UPDATE contacts SET is_company=true, is_simples_nacional=false WHERE id={client.id}")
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

async fn stored_taxes(invoice_id: i64) -> laravel::Result<(i64, i64, i64, i64)> {
    Ok(
        query!("SELECT irrf_cents, csll_cents, iss_cents, net_cents FROM invoices WHERE id={invoice_id}")
            .select_one_as()
            .await?
            .expect("invoice"),
    )
}

/// High-value (R$ 10,000.00, well above the R$ 10.00 waiver) exemptions:
/// Simples provider, autonomous provider, `iss_fixo + iss_withheld`, and Simples client (IN RFB 2.356/2026 art. 27).
#[laravel::test]
async fn high_value_exemptions_zero_the_right_taxes(app: Application) -> laravel::Result<()> {
    app.travel_to("2027-06-05T15:00:00Z".parse::<Timestamp>()?);
    let (firm, admin, client, case) = setup().await?;
    let cat = category(firm.id, "honorarios_contratuais").await?;
    query!("UPDATE contacts SET is_company=true, is_simples_nacional=NULL WHERE id={client.id}")
        .update()
        .await?;
    assert_provider_exemptions(firm.id, admin.id, client.id, case.id, cat).await?;
    assert_iss_fixo_exemption(firm.id, admin.id, client.id, case.id, cat).await?;
    assert_client_simples_exemption(firm.id, admin.id, client.id, case.id, cat).await
}

async fn assert_provider_exemptions(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    cat: i64,
) -> laravel::Result<()> {
    for (legal_form, regime, recognition, day) in [
        ("sociedade", "simples_nacional", "competencia", "2027-06-02"),
        ("autonomo_pf", "carne_leao", "caixa", "2027-06-03"),
    ] {
        query!(
            "UPDATE firms SET legal_form={legal_form}, tax_regime={regime}, revenue_recognition={recognition},
             iss_rate_bps=500, iss_withheld=true, iss_fixo=false WHERE id={firm_id}"
        )
        .update()
        .await?;
        let (inv, _) = issue_invoice(firm_id, admin_id, client_id, case_id, cat, "2027-06-01", day, 1_000_000).await?;
        assert_eq!(stored_taxes(inv).await?, (0, 0, 0, 1_000_000));
    }
    Ok(())
}

async fn assert_iss_fixo_exemption(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    cat: i64,
) -> laravel::Result<()> {
    query!("UPDATE firms SET legal_form='sociedade', tax_regime='lucro_presumido', iss_rate_bps=500, iss_withheld=true, iss_fixo=true WHERE id={firm_id}")
        .update()
        .await?;
    query!("UPDATE contacts SET is_simples_nacional=false WHERE id={client_id}")
        .update()
        .await?;
    let (inv_fixo, _) = issue_invoice(
        firm_id,
        admin_id,
        client_id,
        case_id,
        cat,
        "2027-06-01",
        "2027-06-04",
        1_000_000,
    )
    .await?;
    assert_eq!(stored_taxes(inv_fixo).await?, (15_000, 10_000, 0, 975_000));
    Ok(())
}

async fn assert_client_simples_exemption(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
    case_id: i64,
    cat: i64,
) -> laravel::Result<()> {
    query!("UPDATE contacts SET is_simples_nacional=NULL WHERE id={client_id}")
        .update()
        .await?;
    let entry = approved_entry(firm_id, admin_id, case_id, 1_000_000).await?;
    let draft =
        invoicing::create_draft(firm_id, client_id, &[entry], "2027-06-01", false, None, None, admin_id).await?;
    let preview = invoicing::preview_withholding(firm_id, draft).await?.expect("preview");
    assert!(
        preview
            .missing_answer
            .as_deref()
            .unwrap_or("")
            .contains("Simples Nacional")
    );
    let err = invoicing::emit(firm_id, draft, cat, "2027-06-30", "2027-06-05", admin_id)
        .await
        .expect_err("unanswered client Simples Nacional must block emission");
    assert_eq!(err.status(), 422);

    invoicing::set_client_simples_nacional(firm_id, client_id, true, admin_id).await?;
    invoicing::emit(firm_id, draft, cat, "2027-06-30", "2027-06-05", admin_id).await?;
    assert_eq!(stored_taxes(draft).await?, (0, 0, 0, 1_000_000));
    Ok(())
}

/// The database triggers must refuse an invoice whose net or linked receivable title is wrong ONLY by `csll_cents`.
#[laravel::test]
async fn database_triggers_refuse_invoice_wrong_only_by_csll(_: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let cat = category(firm.id, "honorarios_contratuais").await?;
    let member = member_id(firm.id, admin.id).await?;
    let draft = draft_with_snapshot(firm.id, admin.id, client.id, case.id).await?;
    let title_975 = create_fee_title(firm.id, cat, client.id, member, admin.id, 975_000).await?;
    let title_985 = create_fee_title(firm.id, cat, client.id, member, admin.id, 985_000).await?;

    // Case 1: fee title is right (975_000), but `net_cents` ignores `csll_cents = 10_000` (985_000).
    let wrong_net = emit_raw_with_csll(firm.id, draft, title_975, 985_000)
        .await
        .expect_err("guard_invoice must refuse net wrong only by csll_cents");
    let net_msg = format!("{wrong_net:?}");
    assert!(
        net_msg.contains("invoice net amount does not match fee and expense subtotals"),
        "{net_msg}"
    );

    // Case 2: `net_cents` is right (975_000), but linked fee title is wrong ONLY by `csll_cents` (985_000).
    let wrong_title = emit_raw_with_csll(firm.id, draft, title_985, 975_000)
        .await
        .expect_err("guard_invoice_expense_receivable must refuse fee title wrong only by csll_cents");
    let title_msg = format!("{wrong_title:?}");
    assert!(
        title_msg.contains("invoice fee title does not match its fee subtotal"),
        "{title_msg}"
    );
    Ok(())
}

async fn draft_with_snapshot(firm_id: i64, admin_id: i64, client_id: i64, case_id: i64) -> laravel::Result<i64> {
    let entry = approved_entry(firm_id, admin_id, case_id, 1_000_000).await?;
    let draft =
        invoicing::create_draft(firm_id, client_id, &[entry], "2027-06-01", false, None, None, admin_id).await?;
    query!(
        "UPDATE invoice_items SET minutes_snapshot=60, worked_on_snapshot='2027-06-01'::date,
         rate_cents_snapshot=1000000, band_code_snapshot='associado_pleno'
         WHERE firm_id={firm_id} AND invoice_id={draft} AND kind='tempo'"
    )
    .update()
    .await?;
    Ok(draft)
}

pub(super) async fn create_fee_title(
    firm_id: i64,
    cat: i64,
    client_id: i64,
    member: i64,
    admin_id: i64,
    amount_cents: i64,
) -> laravel::Result<i64> {
    let ids = finance::create_titles(
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id: cat,
            default_account_id: None,
            contact_id: Some(client_id),
            legal_case_id: None,
            description: "Honorários teste CSLL",
            document_number: Some("2027/009999"),
            issued_on: "2027-06-02",
            due_on: "2027-06-30",
            competence_month: "2027-06-01",
            amount_cents,
            installments: 1,
            created_by: member,
            audit_user_id: admin_id,
        },
    )
    .await?;
    Ok(ids[0])
}

async fn emit_raw_with_csll(firm_id: i64, draft: i64, title_id: i64, net_cents: i64) -> laravel::Result<()> {
    let desc = laravel::crypt::encrypt_string("Honorários teste")?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_emit','on',true)")
            .statement()
            .await?;
        tx.query(
            "UPDATE invoices SET status='emitida', invoice_number='2027/009999', issued_on='2027-06-02'::date,
             due_on='2027-06-30'::date, service_description=$1, gross_cents=1000000, expense_cents=0,
             irrf_cents=15000, csll_cents=10000, csrf_cents=0, iss_cents=0, net_cents=$2,
             contributions_calculated=true, receivable_title_id=$3
             WHERE firm_id=$4 AND id=$5",
        )
        .bind(desc)
        .bind(net_cents)
        .bind(title_id)
        .bind(firm_id)
        .bind(draft)
        .update()
        .await?;
        Ok(())
    })
    .await
}

/// A stored `public_body_level` counts across draft preview, issued invoice, client page and PDF, without the draft box.
/// The rule takes the place of the warning (#479).
#[laravel::test]
async fn public_body_level_sets_the_rule_across_draft_client_and_pdf(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    mark_client_as_union_public_body(firm.id, admin.id, client.id).await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 1_000_000).await?;
    let draft =
        invoicing::create_draft(firm.id, client.id, &[entry], "2027-06-01", false, None, None, admin.id).await?;
    let preview = invoicing::preview_withholding(firm.id, draft).await?.expect("preview");
    assert!(preview.public_body_payer);

    let cat = category(firm.id, "honorarios_contratuais").await?;
    invoicing::emit(firm.id, draft, cat, "2027-06-30", "2027-06-02", admin.id).await?;
    let path = format!("/erp/financeiro/faturamento/{draft}/cliente");
    let page = app.get(&path).acting_as(&admin).await.assert_ok().assert_inertia();
    let basis = page.prop("invoice.withholding_basis").unwrap().to_string();
    assert!(basis.contains("Órgão público federal"), "{basis}");
    let renderer = fake_renderer(&app);
    app.get(format!("{path}.pdf")).acting_as(&admin).await.assert_ok();
    let html = &renderer.pages()[0].html;
    assert!(html.contains("Órgão público federal: retém 4,8% de IRRF"), "{html}");
    assert!(!html.contains("Conferir retenções aplicáveis"), "{html}");
    Ok(())
}

pub(super) async fn mark_client_as_union_public_body(
    firm_id: i64,
    admin_id: i64,
    client_id: i64,
) -> laravel::Result<()> {
    query!("UPDATE contacts SET is_company=true WHERE id={client_id}")
        .update()
        .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm_id}")
        .update()
        .await?;
    let member = member_id(firm_id, admin_id).await?;
    app::services::payments::save_payer_document(firm_id, client_id, "cnpj", "99999999000191", member, admin_id)
        .await?;
    nfse::save_client_details(
        firm_id,
        client_id,
        admin_id,
        nfse::ClientDetails {
            public_body_level: Some("1".to_owned()),
            ..nfse::ClientDetails::default()
        },
    )
    .await
}

/// A historical invoice with `csrf_cents = 0` must not show "CSLL retida (1%)". The rule of a public payer is a note for
/// the firm: the client does not read it (#519).
#[laravel::test]
async fn legacy_historical_invoice_hides_csll_and_the_notes_of_the_firm(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    let cat = category(firm.id, "honorarios_contratuais").await?;
    let entry = approved_entry(firm.id, admin.id, case.id, 50_000).await?;
    let draft = invoicing::create_draft(firm.id, client.id, &[entry], "2026-12-01", true, None, None, admin.id).await?;
    invoicing::emit(firm.id, draft, cat, "2026-12-31", "2026-12-21", admin.id).await?;

    let path = format!("/erp/financeiro/faturamento/{draft}/cliente");
    let page = app.get(&path).acting_as(&admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("invoice.legacy_tax_rules").unwrap(), true);
    let renderer = fake_renderer(&app);
    app.get(format!("{path}.pdf")).acting_as(&admin).await.assert_ok();
    let html = &renderer.pages()[0].html;
    for note in ["1.234/2012", "CSLL retida", "IN RFB 2.356/2026", "Conferir retenções"] {
        assert!(!html.contains(note), "{note}: {html}");
    }
    Ok(())
}

/// An early invoice (before `tax_start`) marks `contributions_not_calculated` on the receivable title and reminder.
#[laravel::test]
async fn early_invoice_marks_not_calculated_on_title_and_reminder(app: Application) -> laravel::Result<()> {
    let (firm, admin, client, case) = setup().await?;
    query!(
        "UPDATE contacts SET is_company=true, is_simples_nacional=false, email='c@example.com' WHERE id={client.id}"
    )
    .update()
    .await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    let cat = category(firm.id, "honorarios_contratuais").await?;
    let (_, number) = issue_invoice(
        firm.id,
        admin.id,
        client.id,
        case.id,
        cat,
        "2027-02-01",
        "2027-02-10",
        1_000_000,
    )
    .await?;
    let title_id = title_id_for_number(firm.id, &number).await?;
    let titles = finance::titles(firm.id, "receber").await?;
    assert!(
        titles
            .iter()
            .any(|t| t.id == title_id && t.contributions_not_calculated)
    );

    app.travel_to("2028-01-05T15:00:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let body = query!("SELECT body FROM collection_outbox WHERE firm_id={firm.id} AND title_id={title_id} LIMIT 1")
        .scalar::<String>()
        .await?
        .expect("outbox row");
    assert!(body.contains("não está calculada na fatura"), "{body}");
    Ok(())
}
