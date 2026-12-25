//! What a public body or a company of the Union withholds from the fee (#479, ADR 0039; IN RFB 2.356/2026).

use super::typed_withholding::{PAGE, Scene, message, scene, stored};
use super::*;
use crate::common::finance::member_id;
use crate::common::pdf::fake_renderer;
use app::services::{contact_merge, payments};

const CNPJ: &str = "99999999000191";
const OLD_WARNING: &str = "Conferir retenções aplicáveis a órgão público pagador";

/// The firm and its client in June 2027, under the new rules.
async fn june(app: &Application) -> laravel::Result<Scene> {
    let s = scene(app).await?;
    app.travel_to("2027-06-05T15:00:00Z".parse::<Timestamp>()?);
    Ok(s)
}

fn answer_url(client_id: i64) -> String {
    format!("{PAGE}/clientes/{client_id}/pagador")
}

/// Answers on the draft page who pays, with the CNPJ of the client.
async fn answer(app: &Application, s: &Scene, payer: &str, agreement: &str) {
    let revision = revision(s.client_id).await.expect("revision");
    app.patch(answer_url(s.client_id))
        .acting_as(&s.admin)
        .json(json!({"payer": payer, "csll_agreement": agreement, "document": CNPJ, "revision": revision}))
        .await
        .assert_redirect();
}

/// What the draft page would show now; blank without a document.
async fn revision(client_id: i64) -> laravel::Result<String> {
    let stored = query!("SELECT updated_at::text FROM finance_contact_documents WHERE contact_id={client_id}")
        .scalar::<String>()
        .await?;
    Ok(stored.unwrap_or_default())
}

async fn rule(invoice: i64) -> laravel::Result<Option<String>> {
    Ok(query!("SELECT withholding_rule FROM invoices WHERE id={invoice}")
        .scalar::<Option<String>>()
        .await?
        .flatten())
}

type Answers = (Option<String>, Option<bool>, Option<bool>);

async fn answers(client_id: i64) -> laravel::Result<Answers> {
    Ok(query!(
        "SELECT public_body_level,federal_state_company,csll_agreement FROM finance_contact_documents WHERE contact_id={client_id}"
    )
    .select_one_as::<Answers>()
    .await?
    .unwrap_or_default())
}

async fn client_pdf(app: &Application, s: &Scene, invoice: i64) -> String {
    let renderer = fake_renderer(app);
    app.get(format!("{PAGE}/{invoice}/cliente.pdf"))
        .acting_as(&s.admin)
        .await
        .assert_ok();
    renderer.pages()[0].html.clone()
}

/// Payer, agreement, fee, IRRF, CSLL and the rule that the invoice keeps.
const EXAMPLES: [(&str, &str, i64, i64, i64, &str); 11] = [
    ("1", "", 1_000_000, 48_000, 10_000, "uniao"),
    ("estatal_federal", "", 1_000_000, 48_000, 10_000, "estatal_federal"),
    ("2", "nao", 1_000_000, 48_000, 0, "estado_municipio"),
    ("2", "sim", 1_000_000, 48_000, 10_000, "estado_municipio_convenio"),
    ("3", "nao", 1_000_000, 48_000, 0, "estado_municipio"),
    ("4", "nao", 1_000_000, 48_000, 0, "estado_municipio"),
    // A federal body pays through Siafi and withholds any amount. A company of the Union waives R$ 10.00 of both taxes
    // together, and not R$ 10.01.
    ("1", "", 15_000, 720, 150, "uniao"),
    ("estatal_federal", "", 17_249, 0, 0, "estatal_federal"),
    ("estatal_federal", "", 17_250, 828, 173, "estatal_federal"),
    // A city withholds IRRF from any amount; its CSLL of R$ 10.00 is waived alone.
    ("4", "", 10_000, 480, 0, "estado_municipio"),
    ("4", "sim", 100_000, 4_800, 0, "estado_municipio_convenio"),
];

#[laravel::test]
async fn each_payer_withholds_by_its_own_article(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    for (payer, agreement, gross, irrf, csll, expected) in EXAMPLES {
        let case = format!("{payer} {agreement} {gross}");
        answer(&app, &s, payer, agreement).await;
        let draft = s.draft(&[gross], "2027-06-01").await?;
        let preview = s.preview(draft).await?;
        assert_eq!(preview.missing_answer, None, "{case}");
        assert_eq!(
            (preview.irrf_rate_bps, preview.public_body_payer),
            (480, true),
            "{case}"
        );
        let net = (gross - irrf - csll).to_string();
        assert_eq!(preview.net_cents.as_deref(), Some(net.as_str()), "{case}");
        s.emit(draft, "2027-06-05").await?;
        assert_eq!(
            stored(draft).await?,
            (irrf, csll, 0, None, gross - irrf - csll),
            "{case}"
        );
        assert_eq!(rule(draft).await?.as_deref(), Some(expected), "{case}");
    }
    Ok(())
}

/// The warning goes away where ActaZ calculates, and the page and the PDF say by which rule.
#[laravel::test]
async fn the_client_sees_the_rates_of_the_rule(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    answer(&app, &s, "estatal_federal", "").await;
    let draft = s.draft(&[1_000_000], "2027-06-01").await?;
    s.emit(draft, "2027-06-05").await?;
    let page = app
        .get(format!("{PAGE}/{draft}/cliente"))
        .acting_as(&s.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("invoice.irrf_rate_bps").unwrap(), 480);
    let note = page.prop("invoice.withholding_basis").unwrap().to_string();
    assert!(note.contains("Empresa estatal federal"), "{note}");
    let html = client_pdf(&app, &s, draft).await;
    assert!(
        html.contains("IRRF retido (4,8%)") && html.contains("arts. 13 e 14"),
        "{html}"
    );
    assert!(!html.contains(OLD_WARNING), "{html}");
    Ok(())
}

/// Art. 22, XI: nobody withholds from a firm in Simples Nacional, and no answer is needed for that.
#[laravel::test]
async fn a_firm_in_simples_receives_the_whole_fee(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    query!("UPDATE firms SET tax_regime='simples_nacional' WHERE id={s.firm_id}")
        .update()
        .await?;
    let entry = approved_entry(s.firm_id, s.admin.id, s.case_id, 1_000_000).await?;
    let (firm, client, admin) = (s.firm_id, s.client_id, s.admin.id);
    let draft = invoicing::create_draft(firm, client, &[entry], "2027-06-01", true, None, None, admin).await?;
    s.emit(draft, "2027-06-05").await?;
    assert_eq!(stored(draft).await?, (0, 0, 0, None, 1_000_000));
    assert_eq!(rule(draft).await?.as_deref(), Some("escritorio_simples"));
    let html = client_pdf(&app, &s, draft).await;
    assert!(
        html.contains("optante pelo Simples Nacional") && !html.contains(OLD_WARNING),
        "{html}"
    );
    assert!(!html.contains("IRRF retido") && !html.contains("CSLL retida"), "{html}");
    Ok(())
}

/// Reimbursed expenses are not in the service note, so nothing is withheld on them and the draft says what to send. The
/// client's document has the rule, and never that request.
#[laravel::test]
async fn reimbursed_expenses_stay_out_of_the_base_with_a_note(app: Application) -> laravel::Result<()> {
    let _receipts = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let s = june(&app).await?;
    answer(&app, &s, "1", "").await;
    let entry = approved_entry(s.firm_id, s.admin.id, s.case_id, 1_000_000).await?;
    let expense = reimbursable_expense(s.firm_id, s.admin.id, s.case_id, 25_000).await?;
    add_expense_receipt(s.firm_id, expense).await?;
    let (firm, client, admin) = (s.firm_id, s.client_id, s.admin.id);
    let draft = invoicing::create_draft_with_expenses(
        firm,
        client,
        &[entry],
        &[expense],
        "2027-06-01",
        false,
        None,
        None,
        admin,
    )
    .await?;
    let notes = s.preview(draft).await?.withholding_notes.join("\n");
    assert!(notes.contains("As despesas ficam fora da NFS-e"), "{notes}");
    s.emit(draft, "2027-06-05").await?;
    assert_eq!(stored(draft).await?, (48_000, 10_000, 0, None, 942_000 + 25_000));
    let html = client_pdf(&app, &s, draft).await;
    assert!(html.contains("Órgão público federal: retém 4,8% de IRRF"), "{html}");
    assert!(!html.contains("As despesas ficam fora"), "{html}");
    Ok(())
}

/// The draft says "public body" and nobody said which one: ActaZ asks, and the draft itself takes the answer.
#[laravel::test]
async fn a_missing_answer_stops_the_invoice_and_the_draft_takes_it(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    let entry = approved_entry(s.firm_id, s.admin.id, s.case_id, 1_000_000).await?;
    let (firm, client, admin) = (s.firm_id, s.client_id, s.admin.id);
    let draft = invoicing::create_draft(firm, client, &[entry], "2027-06-01", true, None, None, admin).await?;
    let refused = s.emit(draft, "2027-06-05").await.expect_err("which government");
    assert!(message(&refused).contains("de qual governo ele é"));

    let save = |fields: &[(&'static str, &'static str)]| {
        app.patch(answer_url(client)).acting_as(&s.admin).form(fields.to_vec())
    };
    save(&[("payer", "2")]).await.assert_invalid(&["document"]);
    save(&[("payer", ""), ("document", CNPJ)])
        .await
        .assert_invalid(&["payer"]);
    save(&[("payer", "7"), ("document", CNPJ)])
        .await
        .assert_invalid(&["public_body_level"]);
    save(&[("payer", "2"), ("document", "11111111111111")])
        .await
        .assert_invalid(&["document"]);
    assert_eq!(answers(client).await?, Answers::default());

    answer(&app, &s, "2", "").await;
    let refused = s.emit(draft, "2027-06-05").await.expect_err("agreement");
    assert!(message(&refused).contains("tem convênio com a União"));
    // The CNPJ is known now, so the form does not send it again.
    let shown = s.preview(draft).await?.payer.revision.expect("the page shows it");
    app.patch(answer_url(client))
        .acting_as(&s.admin)
        .json(json!({"payer": "2", "csll_agreement": "sim", "revision": shown}))
        .await
        .assert_redirect();
    s.emit(draft, "2027-06-05").await?;
    assert_eq!(stored(draft).await?, (48_000, 10_000, 0, None, 942_000));
    Ok(())
}

/// The box of the draft and the client's answer say opposite things: neither one wins in silence.
#[laravel::test]
async fn the_box_and_a_private_client_do_not_go_together(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    answer(&app, &s, "0", "").await;
    let entry = approved_entry(s.firm_id, s.admin.id, s.case_id, 1_000_000).await?;
    let (firm, client, admin) = (s.firm_id, s.client_id, s.admin.id);
    let draft = invoicing::create_draft(firm, client, &[entry], "2027-06-01", true, None, None, admin).await?;
    let refused = s.emit(draft, "2027-06-05").await.expect_err("opposite answers");
    assert!(message(&refused).contains("os dados do cliente dizem que ele não é um"));
    Ok(())
}

/// A typed amount replaces IRRF and CSLL, so no answer about the payer is missing for it (#485).
#[laravel::test]
async fn a_typed_amount_still_replaces_the_calculation(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    let entry = approved_entry(s.firm_id, s.admin.id, s.case_id, 1_000_000).await?;
    let (firm, client, admin) = (s.firm_id, s.client_id, s.admin.id);
    let unknown = invoicing::create_draft(firm, client, &[entry], "2027-06-01", true, None, None, admin).await?;
    s.type_amount(unknown, "580,00").await?;
    s.emit(unknown, "2027-06-05").await?;

    answer(&app, &s, "estatal_federal", "").await;
    let company = s.draft(&[1_000_000], "2027-06-01").await?;
    assert_eq!(s.preview(company).await?.typed_field, Some("orgao_publico"));
    s.type_amount(company, "580,00").await?;
    s.emit(company, "2027-06-05").await?;
    for invoice in [unknown, company] {
        assert_eq!(stored(invoice).await?, (0, 0, 0, Some(58_000), 942_000));
        assert_eq!(rule(invoice).await?, None);
    }
    Ok(())
}

/// Only the rules from the start date on are calculated: an earlier invoice keeps its amounts, and says to the
/// client what was not withheld, without the notes of the firm (#519).
#[laravel::test]
async fn before_the_start_nothing_changes(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    for (payer, month) in [("1", "2027-01-01"), ("estatal_federal", "2027-01-01")] {
        answer(&app, &s, payer, "").await;
        let draft = s.draft(&[1_000_000], month).await?;
        assert_eq!(s.preview(draft).await?.typed_field, Some("orgao_publico"));
        s.emit(draft, "2027-01-20").await?;
        assert_eq!(stored(draft).await?, (15_000, 0, 0, None, 985_000));
        assert_eq!(rule(draft).await?, None);
        let html = client_pdf(&app, &s, draft).await;
        assert!(
            html.contains("PIS, COFINS e CSLL não foram descontados nesta fatura"),
            "{html}"
        );
        for note in [OLD_WARNING, "IN RFB", "1.234/2012"] {
            assert!(!html.contains(note), "{note}: {html}");
        }
    }
    Ok(())
}

/// An issued invoice keeps the rule it was issued with, whatever the client answers later.
#[laravel::test]
async fn an_issued_invoice_keeps_its_rule(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    answer(&app, &s, "2", "nao").await;
    let draft = s.draft(&[1_000_000], "2027-06-01").await?;
    s.emit(draft, "2027-06-05").await?;
    let before = client_pdf(&app, &s, draft).await;
    answer(&app, &s, "1", "").await;
    assert_eq!(client_pdf(&app, &s, draft).await, before);
    assert_eq!(stored(draft).await?, (48_000, 0, 0, None, 952_000));
    // The database lets these updates change an issued invoice: the number of the note, the encryption key, and the
    // cancellation. None of them may take another rule along.
    for (setting, update, refusal) in [
        (
            "actaz.invoice_nsfe_replace",
            "UPDATE invoices SET nsfe_number='1',nsfe_issued_on='2027-06-05',withholding_rule='uniao' WHERE id=$1",
            "NFS-e data is immutable",
        ),
        (
            "actaz.invoice_key_rotation",
            "UPDATE invoices SET service_description='outra',withholding_rule='uniao' WHERE id=$1",
            "invoice state is immutable",
        ),
        (
            "actaz.invoice_cancel",
            "UPDATE invoices SET status='cancelada',withholding_rule='uniao' WHERE id=$1",
            "invoice state is immutable",
        ),
    ] {
        let said = refused_update(setting, update, draft).await;
        assert!(said.contains(refusal), "{setting}: {said}");
    }
    assert_eq!(rule(draft).await?.as_deref(), Some("estado_municipio"));
    Ok(())
}

/// What the database answers to an update of an issued invoice, with the setting that opens the way for it.
async fn refused_update(setting: &'static str, update: &'static str, invoice: i64) -> String {
    let done = db::transaction(async |tx| {
        tx.query("SELECT set_config($1,'on',true)")
            .bind(setting)
            .statement()
            .await?;
        tx.query(update).bind(invoice).update().await?;
        Ok(())
    })
    .await;
    done.err()
        .map_or_else(|| "accepted".to_owned(), |error| format!("{error:?}"))
}

/// The answers belong to the CNPJ and to the level they were given for.
#[laravel::test]
async fn another_government_or_cnpj_starts_without_the_old_answers(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    let level = |level: &str| Some(level.to_owned());
    answer(&app, &s, "2", "sim").await;
    assert_eq!(answers(s.client_id).await?, (level("2"), None, Some(true)));
    answer(&app, &s, "2", "").await;
    assert_eq!(
        answers(s.client_id).await?,
        (level("2"), None, None),
        "\"not known\" is an answer too"
    );
    answer(&app, &s, "2", "sim").await;
    answer(&app, &s, "4", "").await;
    assert_eq!(answers(s.client_id).await?, (level("4"), None, None));
    answer(&app, &s, "estatal_federal", "sim").await;
    assert_eq!(answers(s.client_id).await?, (level("0"), Some(true), None));
    answer(&app, &s, "0", "").await;
    assert_eq!(answers(s.client_id).await?, (level("0"), Some(false), None));

    answer(&app, &s, "estatal_federal", "").await;
    let member = member_id(s.firm_id, s.admin.id).await?;
    payments::save_payer_document(s.firm_id, s.client_id, "cnpj", "12ABC34501DE35", member, s.admin.id).await?;
    assert_eq!(answers(s.client_id).await?, Answers::default());
    Ok(())
}

/// A page that stayed open answers for the CNPJ it showed, never for the one that somebody saved in the meantime.
#[laravel::test]
async fn an_answer_for_older_data_is_refused(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    let member = member_id(s.firm_id, s.admin.id).await?;
    let late_answer = |document: &'static str, shown: String| {
        app.patch(answer_url(s.client_id))
            .acting_as(&s.admin)
            .json(json!({"payer": "1", "csll_agreement": "", "document": document, "revision": shown}))
    };
    let without_document = revision(s.client_id).await?;
    payments::save_payer_document(s.firm_id, s.client_id, "cnpj", CNPJ, member, s.admin.id).await?;
    late_answer("12ABC34501DE35", without_document)
        .await
        .assert_invalid(&["payer"]);

    let first_number = revision(s.client_id).await?;
    payments::save_payer_document(s.firm_id, s.client_id, "cnpj", "12ABC34501DE35", member, s.admin.id).await?;
    let second_number = revision(s.client_id).await?;
    late_answer("", first_number).await.assert_invalid(&["payer"]);
    assert_eq!(answers(s.client_id).await?, Answers::default());
    assert_eq!(revision(s.client_id).await?, second_number, "nothing was saved");

    late_answer("", second_number).await.assert_redirect();
    assert_eq!(answers(s.client_id).await?, (Some("1".to_owned()), None, None));
    Ok(())
}

/// Under the limit nothing is withheld, and the client's document says so instead of naming the rates.
#[laravel::test]
async fn the_client_reads_that_a_small_amount_is_waived(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    answer(&app, &s, "estatal_federal", "").await;
    let draft = s.draft(&[17_249], "2027-06-01").await?;
    s.emit(draft, "2027-06-05").await?;
    let html = client_pdf(&app, &s, draft).await;
    assert!(html.contains("não passa de R$ 10,00 e é dispensada"), "{html}");
    assert!(!html.contains("retém 4,8%"), "{html}");
    Ok(())
}

/// In a merge of the same CNPJ the agreement comes only with the level it was answered for.
#[laravel::test]
async fn a_merge_never_mixes_the_answers_of_two_governments(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    let member = member_id(s.firm_id, s.admin.id).await?;
    for (target_level, expected) in [
        (None, (Some("2".to_owned()), None, Some(true))),
        (Some("2"), (Some("2".to_owned()), None, Some(true))),
        (Some("4"), (Some("4".to_owned()), None, None)),
    ] {
        let source = create!(Contact::factory() { firm_id: s.firm_id, contact_type: "client", status: "active", name: "Origem" }).await?;
        let target = create!(Contact::factory() { firm_id: s.firm_id, contact_type: "client", status: "active", name: "Destino" }).await?;
        for (contact, level, agreement) in [(source.id, Some("2"), Some(true)), (target.id, target_level, None)] {
            payments::save_payer_document(s.firm_id, contact, "cnpj", CNPJ, member, s.admin.id).await?;
            let mut details = nfse::ClientDetails::default();
            details.set_payer(level, agreement)?;
            nfse::save_client_details(s.firm_id, contact, s.admin.id, details).await?;
        }
        contact_merge::merge(&s.admin, s.firm_id, source.id, target.id).await?;
        assert_eq!(answers(target.id).await?, expected, "{target_level:?}");
    }
    Ok(())
}

/// A public body is never an individual, even when the contact was saved as one.
#[laravel::test]
async fn a_government_withholds_although_the_contact_is_no_company(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    query!("UPDATE contacts SET is_company=false,is_simples_nacional=NULL WHERE id={s.client_id}")
        .update()
        .await?;
    answer(&app, &s, "4", "nao").await;
    let draft = s.draft(&[1_000_000], "2027-06-01").await?;
    s.emit(draft, "2027-06-05").await?;
    assert_eq!(stored(draft).await?, (48_000, 0, 0, None, 952_000));
    Ok(())
}

#[laravel::test]
async fn only_finance_managers_answer_and_only_for_their_clients(app: Application) -> laravel::Result<()> {
    let s = june(&app).await?;
    let form = || [("payer", "1"), ("document", CNPJ)];
    let reader = User::query()
        .filter(User::email.eq("supervisionado@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;
    grant_finance_permission(s.firm_id, reader.id, "finance.view").await?;
    app.patch(answer_url(s.client_id))
        .acting_as(&reader)
        .form(form())
        .await
        .assert_status(403);
    assert_eq!(answers(s.client_id).await?, Answers::default());

    let lead = create!(Contact::factory() { firm_id: s.firm_id, contact_type: "lead", status: "active", name: "Lead" })
        .await?;
    let other = create!(Firm::factory() {}).await?;
    let foreign =
        create!(Contact::factory() { firm_id: other.id, contact_type: "client", status: "active", name: "Outro" })
            .await?;
    for contact in [lead.id, foreign.id, 9_999_999] {
        app.patch(answer_url(contact))
            .acting_as(&s.admin)
            .form(form())
            .await
            .assert_not_found();
        assert_eq!(answers(contact).await?, Answers::default());
    }
    query!("UPDATE contacts SET anonymized_at=now() WHERE id={s.client_id}")
        .update()
        .await?;
    app.patch(answer_url(s.client_id))
        .acting_as(&s.admin)
        .form(form())
        .await
        .assert_not_found();
    Ok(())
}
