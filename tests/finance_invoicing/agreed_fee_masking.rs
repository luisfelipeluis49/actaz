//! Agreed fees of a sealed case, and what names a case on an invoice (#519).
use super::agreed_fees::{LIST, Scene, scene};
use super::agreed_fees_rules::{monthly_plan, plan_path};
use super::*;
use crate::common::finance::category;
use crate::common::members::member_with_permissions;
use crate::common::pdf::fake_renderer;
use app::services::case_sealing;

const NUMBER: &str = "0001234-55.2027.8.26.0100";
const TITLE: &str = "Dossiê Aurora";

async fn name_case(s: &Scene, number: Option<&str>) -> laravel::Result<()> {
    query!("UPDATE legal_cases SET case_number={number},title={TITLE} WHERE id={s.case.id}")
        .update()
        .await?;
    Ok(())
}

async fn seal(s: &Scene) -> laravel::Result<()> {
    let mut case = LegalCase::find_or_fail(s.case.id).await?;
    case.seal(s.admin.id).await?;
    case_sealing::follow(s.firm.id, s.case.id, true).await
}

/// A draft with an hour, an expense and a month of the case.
async fn full_draft(s: &Scene) -> laravel::Result<i64> {
    let entry = approved_entry(s.firm.id, s.admin.id, s.case.id, 35_000).await?;
    let expense = reimbursable_expense(s.firm.id, s.admin.id, s.case.id, 9_000).await?;
    add_expense_receipt(s.firm.id, expense).await?;
    let month = invoicing::FeeKey::parse(&s.month("2027-02")).expect("code");
    let draft = invoicing::NewDraft {
        client_id: s.client.id,
        time_entry_ids: &[entry],
        case_expense_ids: &[expense],
        fees: &[month],
        competence_month: "2027-03-01",
        public_body_payer: false,
        client_is_company: None,
        client_is_simples_nacional: None,
        free_text: None,
        created_by: s.admin.id,
    };
    invoicing::create_draft_from(s.firm.id, draft).await
}

async fn snapshots(invoice: i64) -> laravel::Result<Vec<Option<String>>> {
    let rows = query!("SELECT case_number_snapshot FROM invoice_items WHERE invoice_id={invoice} ORDER BY id")
        .select_as::<(Option<String>,)>()
        .await?;
    Ok(rows.into_iter().map(|(number,)| number).collect())
}

/// The page of the client and its PDF, as one text each.
async fn client_texts(app: &Application, user: &User, invoice: i64) -> [String; 2] {
    let page = app.get(format!("{LIST}/{invoice}/cliente")).acting_as(user).await;
    page.assert_ok();
    let renderer = fake_renderer(app);
    let pdf = app.get(format!("{LIST}/{invoice}/cliente.pdf")).acting_as(user).await;
    pdf.assert_ok();
    // The data of a page is JSON, which may write a slash as "\/".
    [page.text().replace("\\/", "/"), renderer.pages().remove(0).html]
}

#[laravel::test]
async fn a_case_sealed_after_the_draft_is_not_named_on_the_invoice(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    name_case(&s, Some(NUMBER)).await?;
    let draft = full_draft(&s).await?;
    seal(&s).await?;
    s.emit(draft).await?;
    assert_eq!(snapshots(draft).await?, vec![Some("Processo restrito".to_owned()); 3]);
    for text in client_texts(&app, &s.admin, draft).await {
        assert!(!text.contains(NUMBER) && !text.contains(TITLE), "{text}");
        assert!(text.contains("Honorários mensais"));
    }
    Ok(())
}

#[laravel::test]
async fn sealing_a_case_takes_its_number_out_of_issued_invoices(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    name_case(&s, Some(NUMBER)).await?;
    let invoice = full_draft(&s).await?;
    s.emit(invoice).await?;
    for text in client_texts(&app, &s.admin, invoice).await {
        assert!(text.contains(NUMBER), "{text}");
    }
    seal(&s).await?;
    assert_eq!(snapshots(invoice).await?, vec![Some("Processo restrito".to_owned()); 3]);
    for text in client_texts(&app, &s.admin, invoice).await {
        assert!(!text.contains(NUMBER), "{text}");
    }
    let forged = query!(
        "UPDATE invoice_items SET amount_cents=1,case_number_snapshot='Processo restrito' WHERE invoice_id={invoice}"
    )
    .update()
    .await;
    assert!(forged.is_err(), "nothing else of an issued item changes");
    Ok(())
}

/// The title of the case is the firm's own name for it.
#[laravel::test]
async fn a_case_without_a_number_is_not_named_to_the_client(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    name_case(&s, None).await?;
    let invoice = full_draft(&s).await?;
    s.emit(invoice).await?;
    for text in client_texts(&app, &s.admin, invoice).await {
        assert!(!text.contains(TITLE), "{text}");
        assert!(text.contains("Honorários mensais — 02/2027"), "{text}");
    }
    Ok(())
}

#[laravel::test]
async fn only_who_sees_the_case_issues_its_fee(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.retainer().await?;
    let draft = s.draft(&[&s.month("2027-02")]).await?;
    seal(&s).await?;
    let clerk = member_with_permissions(&s.firm, &["finance.view", "finance.manage"]).await?;
    let category = category(s.firm.id, "honorarios_contratuais").await?;
    let form = json!({"category_id":category,"due_on":"2027-03-31","issued_on":"2027-03-10"});
    let issue = async |user: &User| {
        let path = format!("{LIST}/{draft}/emissao");
        app.post(path).acting_as(user).json(form.clone()).await
    };
    issue(&clerk).await.assert_status(404);
    let status = query!("SELECT status FROM invoices WHERE id={draft}")
        .scalar::<String>()
        .await?;
    assert_eq!(status.as_deref(), Some("rascunho"));
    issue(&s.admin).await.assert_redirect();
    Ok(())
}

#[laravel::test]
async fn only_who_sees_the_case_plans_its_fee(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    s.agree("contratual_mensal", 150_000, "2027-01-01").await?;
    seal(&s).await?;
    let clerk = member_with_permissions(&s.firm, &["finance.view", "finance.manage", "law.cases.view"]).await?;
    let save = async |user: &User| {
        app.put(plan_path(s.case.id))
            .acting_as(user)
            .json(monthly_plan(0))
            .await
    };
    save(&clerk).await.assert_status(404);
    assert!(s.due().await?.is_empty());
    save(&s.admin).await.assert_redirect();
    assert_eq!(s.due().await?.len(), 3);
    Ok(())
}
