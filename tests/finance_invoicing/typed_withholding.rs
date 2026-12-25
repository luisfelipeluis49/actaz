//! The federal tax that a client withholds, typed by a person because ActaZ does not calculate it (#485, ADR 0039).

use super::contributions::create_fee_title;
use super::*;
use crate::common::finance::{category, member_id};
use crate::common::pdf::fake_renderer;
use app::services::finance_books;

pub(super) const PAGE: &str = "/erp/financeiro/faturamento";

pub(super) struct Scene {
    pub(super) firm_id: i64,
    pub(super) admin: User,
    pub(super) client_id: i64,
    pub(super) case_id: i64,
    pub(super) category: i64,
}

/// A firm in Lucro Presumido and a company outside Simples, in January 2027.
pub(super) async fn scene(app: &Application) -> laravel::Result<Scene> {
    app.travel_to("2027-01-20T15:00:00Z".parse::<Timestamp>()?);
    let (firm, admin, client, case) = setup().await?;
    query!("UPDATE firms SET tax_regime='lucro_presumido' WHERE id={firm.id}")
        .update()
        .await?;
    query!("UPDATE contacts SET is_company=true,is_simples_nacional=false,email='c@example.com' WHERE id={client.id}")
        .update()
        .await?;
    Ok(Scene {
        firm_id: firm.id,
        admin,
        client_id: client.id,
        case_id: case.id,
        category: category(firm.id, "honorarios_contratuais").await?,
    })
}

impl Scene {
    pub(super) async fn draft(&self, cents: &[i64], month: &str) -> laravel::Result<i64> {
        let mut entries = Vec::new();
        for amount in cents {
            entries.push(approved_entry(self.firm_id, self.admin.id, self.case_id, *amount).await?);
        }
        let (firm, client, admin) = (self.firm_id, self.client_id, self.admin.id);
        invoicing::create_draft(firm, client, &entries, month, false, None, None, admin).await
    }

    pub(super) async fn type_amount(&self, invoice: i64, brl: &str) -> laravel::Result<()> {
        invoicing::set_typed_withholding(self.firm_id, invoice, Some(brl), None, self.admin.id).await
    }

    pub(super) async fn emit(&self, invoice: i64, day: &str) -> laravel::Result<String> {
        invoicing::emit(self.firm_id, invoice, self.category, "2027-12-31", day, self.admin.id).await
    }

    pub(super) async fn preview(&self, invoice: i64) -> laravel::Result<invoicing::WithholdingPreview> {
        Ok(invoicing::preview_withholding(self.firm_id, invoice)
            .await?
            .expect("draft"))
    }
}

/// IRRF, CSLL, ISS, typed amount and what the client pays.
pub(super) async fn stored(invoice: i64) -> laravel::Result<(i64, i64, i64, Option<i64>, i64)> {
    Ok(
        query!(
            "SELECT irrf_cents,csll_cents,iss_cents,typed_withheld_cents,net_cents FROM invoices WHERE id={invoice}"
        )
        .select_one_as()
        .await?
        .expect("invoice"),
    )
}

/// R$ 10.000,00 less R$ 150,00 of calculated IRRF and R$ 465,00 typed by hand: the client pays R$ 9.385,00.
#[laravel::test]
async fn the_client_pays_the_fee_less_the_typed_amount(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    app.patch(format!("{PAGE}/{draft}/retencao-digitada"))
        .acting_as(&s.admin)
        .form([("typed_withheld_brl", "465,00")])
        .await
        .assert_redirect();
    let preview = s.preview(draft).await?;
    assert_eq!(preview.net_cents.as_deref(), Some("938500"));
    assert_eq!(preview.irrf_cents.as_deref(), Some("15000"));
    assert_eq!(
        (preview.csll_cents.as_deref(), preview.typed_field),
        (None, Some("contribuicoes"))
    );

    let number = s.emit(draft, "2027-01-20").await?;
    assert_eq!(stored(draft).await?, (15_000, 0, 0, Some(46_500), 938_500));
    let title_id = title_id_for_number(s.firm_id, &number).await?;
    let titles = finance::titles(s.firm_id, "receber").await?;
    let title = titles.iter().find(|title| title.id == title_id).expect("title");
    assert_eq!(title.amount_cents, "938500");
    assert!(title.withholding_typed && !title.contributions_not_calculated);

    assert_client_documents(&app, &s, draft).await;
    assert_list_and_books(&app, &s).await
}

async fn assert_client_documents(app: &Application, s: &Scene, invoice: i64) {
    let path = format!("{PAGE}/{invoice}/cliente");
    let page = app.get(&path).acting_as(&s.admin).await.assert_ok().assert_inertia();
    assert_eq!(page.prop("invoice.typed_withheld_cents").unwrap(), "46500");
    assert_eq!(page.prop("invoice.csll_cents").unwrap(), &Value::Null);
    let renderer = fake_renderer(app);
    app.get(format!("{path}.pdf")).acting_as(&s.admin).await.assert_ok();
    let html = &renderer.pages()[0].html;
    for text in [
        "Tributos federais retidos (valor digitado)",
        "465,00",
        "digitado pelo escritório",
        "9.385,00",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    assert!(!html.contains("não está calculada") && !html.contains("4,65"), "{html}");
}

async fn assert_list_and_books(app: &Application, s: &Scene) -> laravel::Result<()> {
    let row = invoicing::invoices(s.firm_id).await?.remove(0);
    assert_eq!(row.typed_withheld_cents.as_deref(), Some("46500"));
    let csv = app
        .get(format!("{PAGE}.csv"))
        .acting_as(&s.admin)
        .await
        .assert_ok()
        .text();
    let lines: Vec<_> = csv.trim_end().lines().collect();
    assert!(
        lines[0].contains(",nsfe,tributos_federais_retidos_digitados_centavos,pagamento,"),
        "{csv}"
    );
    assert!(
        lines[1].contains(",1000000,0,15000,,0,0,938500,") && lines[1].ends_with(",46500,aberta,938500"),
        "{csv}"
    );

    let report = finance_books::books_report(s.firm_id, s.admin.id, "2027-01", "2027-01").await?;
    let book = &report.withholding[0];
    assert_eq!(
        (book.irrf_cents.as_deref(), book.csll_cents.as_deref()),
        (Some("15000"), None)
    );
    assert_eq!(
        (book.typed_withheld_cents.as_deref(), book.total_cents.as_str()),
        (Some("46500"), "61500")
    );
    let total = &report.withholding_totals[0];
    assert_eq!(
        (total.total_cents.as_str(), total.not_calculated, total.typed),
        ("61500", 0, 1)
    );
    for kind in ["invoices", "withholding"] {
        let csv = finance_books::accountant_csv(s.firm_id, s.admin.id, kind, "2027-01", "2027-01").await?;
        assert!(csv.trim_end().ends_with(",1000000,15000,,0,0,938500,46500"), "{csv}");
    }
    Ok(())
}

/// Empty is "nobody knows", as before; zero is what a person answered. Both stay apart up to the books.
#[laravel::test]
async fn zero_is_an_answer_and_empty_is_not(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    // Nothing is withheld from R$ 500,00, and a typed zero still has to be in the books.
    let zero = s.draft(&[50_000], "2027-01-01").await?;
    s.type_amount(zero, "0").await?;
    let empty = s.draft(&[50_000], "2027-01-01").await?;
    s.type_amount(empty, "10,00").await?;
    s.type_amount(empty, " ").await?;
    s.emit(zero, "2027-01-20").await?;
    s.emit(empty, "2027-01-20").await?;
    assert_eq!(stored(zero).await?, (0, 0, 0, Some(0), 50_000));
    assert_eq!(stored(empty).await?, (0, 0, 0, None, 50_000));
    let report = finance_books::books_report(s.firm_id, s.admin.id, "2027-01", "2027-01").await?;
    let typed: Vec<_> = report
        .withholding
        .iter()
        .map(|row| row.typed_withheld_cents.as_deref())
        .collect();
    assert_eq!(typed, [Some("0"), None]);
    let totals = &report.withholding_totals[0];
    assert_eq!((totals.not_calculated, totals.typed), (1, 1));
    assert_typed_log(&s, zero, empty).await
}

/// Who typed what, with the amount before it.
async fn assert_typed_log(s: &Scene, zero: i64, empty: i64) -> laravel::Result<()> {
    let log = query!(
        "SELECT user_id,subject_id,metadata FROM activity_log
         WHERE firm_id={s.firm_id} AND action='finance.invoice.withholding_typed' ORDER BY id"
    )
    .select_as::<(i64, i64, Value)>()
    .await?;
    let kind = |cents: &Value| {
        if cents.is_null() {
            json!(null)
        } else {
            json!("contribuicoes")
        }
    };
    let entry = |previous: Value, typed: Value| {
        json!({"kind":"invoice","previous_as":kind(&previous),"typed_as":kind(&typed),
            "previous_cents":previous,"typed_cents":typed})
    };
    assert_eq!(
        log,
        [
            (s.admin.id, zero, entry(json!(null), json!(0))),
            (s.admin.id, empty, entry(json!(null), json!(1_000))),
            (s.admin.id, empty, entry(json!(1_000), json!(null))),
        ]
    );
    Ok(())
}

pub(super) fn message(error: &laravel::Error) -> String {
    assert_eq!(error.status(), 422);
    format!("{error:?}")
}

#[laravel::test]
async fn a_wrong_amount_is_refused_and_nothing_changes(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    for wrong in ["-1,00", "465.00", "4,6,5", "abc", "R$ 10", "1,234"] {
        let refused = s.type_amount(draft, wrong).await.expect_err(wrong);
        assert!(message(&refused).contains("Informe o valor em reais"), "{wrong}");
    }
    // The IRRF of R$ 150,00 is already withheld from the same fee, and something must be left to pay.
    for whole in ["9.850,00", "10.000,00", "99.999,00"] {
        let refused = s.type_amount(draft, whole).await.expect_err("nothing left");
        assert!(message(&refused).contains("menor que os honorários"), "{whole}");
    }
    assert_eq!(s.preview(draft).await?.typed_withheld_cents, None);
    s.type_amount(draft, "9.849,99").await?;

    app.patch(format!("{PAGE}/{draft}/retencao-digitada"))
        .acting_as(&s.admin)
        .form([("typed_withheld_brl", "465.00")])
        .await
        .assert_invalid(&["typed_withheld_brl"]);
    let colleague = crate::common::finance::user("colaborador").await?;
    app.patch(format!("{PAGE}/{draft}/retencao-digitada"))
        .acting_as(&colleague)
        .form([("typed_withheld_brl", "1,00")])
        .await
        .assert_forbidden();
    assert_eq!(s.preview(draft).await?.typed_withheld_cents.as_deref(), Some("984999"));

    let other_firm = Firm::factory().create().await?;
    let foreign = invoicing::set_typed_withholding(other_firm.id, draft, Some("1,00"), None, s.admin.id).await;
    assert_eq!(foreign.expect_err("another firm").status(), 404);
    // At the limit, one cent is left to pay.
    s.emit(draft, "2027-01-20").await?;
    assert_eq!(stored(draft).await?, (15_000, 0, 0, Some(984_999), 1));
    Ok(())
}

/// The city tax that the client withholds comes off as well, and it lowers the most that can be typed.
#[laravel::test]
async fn withheld_iss_and_the_typed_amount_come_off_together(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    query!("UPDATE firms SET iss_rate_bps=500,iss_withheld=true,iss_fixo=false WHERE id={s.firm_id}")
        .update()
        .await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    // R$ 150,00 of IRRF and R$ 500,00 of ISS leave R$ 9.350,00.
    let refused = s.type_amount(draft, "9.350,00").await.expect_err("nothing left");
    assert!(message(&refused).contains("menor que os honorários"));
    s.type_amount(draft, "465,00").await?;
    s.emit(draft, "2027-01-20").await?;
    assert_eq!(stored(draft).await?, (15_000, 0, 50_000, Some(46_500), 888_500));
    Ok(())
}

/// The items can change after the amount was typed, so issuing checks the limit again.
#[laravel::test]
async fn a_smaller_fee_makes_the_typed_amount_wrong(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000, 50_000], "2027-01-01").await?;
    s.type_amount(draft, "600,00").await?;
    let item = query!("SELECT id FROM invoice_items WHERE invoice_id={draft} AND amount_cents=1000000")
        .scalar::<i64>()
        .await?
        .expect("item");
    invoicing::remove_draft_item(s.firm_id, draft, item, s.admin.id).await?;
    let preview = s.preview(draft).await?;
    assert!(
        preview
            .missing_answer
            .expect("refusal")
            .contains("menor que os honorários")
    );
    assert_eq!(preview.net_cents, None);
    let refused = s.emit(draft, "2027-01-20").await.expect_err("nothing left");
    assert!(message(&refused).contains("menor que os honorários"));
    Ok(())
}

/// Sets the columns of an issued invoice without the invoicing service, as only a bug could.
async fn emit_raw(draft: i64, title: i64, net_cents: i64, typed_cents: i64) -> laravel::Result<()> {
    let description = laravel::crypt::encrypt_string("Honorários teste")?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.invoice_emit','on',true)")
            .statement()
            .await?;
        tx.query(
            "UPDATE invoice_items SET minutes_snapshot=60,worked_on_snapshot='2027-01-05',rate_cents_snapshot=1000000,
             band_code_snapshot='associado_pleno' WHERE invoice_id=$1",
        )
        .bind(draft)
        .update()
        .await?;
        tx.query(
            "UPDATE invoices SET status='emitida',invoice_number='2027/009999',issued_on='2027-01-20',due_on='2027-01-30',
             service_description=$1,gross_cents=1000000,irrf_cents=15000,net_cents=$2,contributions_calculated=false,
             receivable_title_id=$3,typed_withheld_cents=$4 WHERE id=$5",
        )
        .bind(description)
        .bind(net_cents)
        .bind(title)
        .bind(typed_cents)
        .bind(draft)
        .update()
        .await?;
        Ok(())
    })
    .await
}

/// The database counts the typed amount in the net amount and in the receivable, and keeps what was typed.
#[laravel::test]
async fn the_database_counts_the_typed_amount(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    s.type_amount(draft, "465,00").await?;
    let member = member_id(s.firm_id, s.admin.id).await?;
    let right = create_fee_title(s.firm_id, s.category, s.client_id, member, s.admin.id, 938_500).await?;
    let without = create_fee_title(s.firm_id, s.category, s.client_id, member, s.admin.id, 985_000).await?;
    for (title, net, typed, expected) in [
        (right, 985_000, 46_500, "invoice net amount does not match"),
        (
            without,
            938_500,
            46_500,
            "invoice fee title does not match its fee subtotal",
        ),
        (without, 985_000, 0, "invoice identity is immutable"),
    ] {
        let refused = emit_raw(draft, title, net, typed).await.expect_err(expected);
        assert!(format!("{refused:?}").contains(expected), "{refused:?}");
    }
    for sql in [
        "UPDATE invoices SET typed_withheld_kind=NULL WHERE id=$1",
        "UPDATE invoices SET typed_withheld_cents=NULL WHERE id=$1",
        "UPDATE invoices SET typed_withheld_kind='outro' WHERE id=$1",
    ] {
        let refused = db::transaction(async |tx| tx.query(sql).bind(draft).update().await).await;
        assert!(format!("{:?}", refused.expect_err(sql)).contains("typed_withheld_kind"));
    }
    emit_raw(draft, right, 938_500, 46_500).await
}

/// After issuing, the amount only changes by cancelling and issuing again, like every other amount.
#[laravel::test]
async fn an_issued_amount_is_immutable(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let typed = s.draft(&[1_000_000], "2027-01-01").await?;
    s.type_amount(typed, "465,00").await?;
    let empty = s.draft(&[1_000_000], "2027-01-01").await?;
    s.emit(typed, "2027-01-20").await?;
    s.emit(empty, "2027-01-20").await?;
    let late = s.type_amount(typed, "1,00").await.expect_err("issued");
    assert_eq!(late.status(), 404);
    for (invoice, sql) in [
        (typed, "UPDATE invoices SET typed_withheld_cents=NULL WHERE id=$1"),
        (typed, "UPDATE invoices SET typed_withheld_cents=0 WHERE id=$1"),
        (typed, "UPDATE invoices SET typed_withheld_kind='recibo' WHERE id=$1"),
        (empty, "UPDATE invoices SET typed_withheld_cents=0 WHERE id=$1"),
        (empty, "UPDATE invoices SET typed_withheld_cents=46500 WHERE id=$1"),
        // The one update that an issued invoice allows cannot carry the amount with it.
        (
            empty,
            "UPDATE invoices SET typed_withheld_cents=0,nsfe_number='7',nsfe_issued_on='2027-01-21' WHERE id=$1",
        ),
    ] {
        let refused = db::transaction(async |tx| tx.query(sql).bind(invoice).update().await).await;
        let refused = format!("{:?}", refused.expect_err(sql));
        assert!(refused.contains("immutable"), "{sql}: {refused}");
    }
    invoicing::cancel(s.firm_id, typed, "Valor retido errado", s.admin.id).await?;
    assert_eq!(stored(typed).await?.3, Some(46_500));
    Ok(())
}

/// The title and the reminder no longer say that a withholding was not calculated: the amount is already less it.
#[laravel::test]
async fn the_reminder_asks_for_the_net_amount_without_the_old_note(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = s.draft(&[1_000_000], "2027-01-01").await?;
    s.type_amount(draft, "465,00").await?;
    let number = s.emit(draft, "2027-01-20").await?;
    let title = title_id_for_number(s.firm_id, &number).await?;
    app.travel_to("2028-01-05T15:00:00Z".parse::<Timestamp>()?);
    app.job(SweepCollectionReminders).await.assert_succeeded();
    let body = query!("SELECT body FROM collection_outbox WHERE firm_id={s.firm_id} AND title_id={title} LIMIT 1")
        .scalar::<String>()
        .await?
        .expect("outbox row");
    assert!(
        body.contains("9385,00") && !body.contains("não está calculada"),
        "{body}"
    );
    Ok(())
}
