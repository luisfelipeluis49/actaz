//! What the client reads: both sides, what was done and where to pay, and nothing that the firm wrote for itself (#519).
use super::agreed_fees::{LIST, Scene, scene};
use super::*;
use crate::common::members::member_with_permissions;
use crate::common::pdf::fake_renderer;
use app::services::client_documents;

/// Written by the firm for itself: the note of an hour, the free text of a draft, and the reminders of the old page.
pub(super) const INTERNAL: [&str; 7] = [
    "Nota interna",
    "Combinar desconto com o sócio",
    "Administrador Demo",
    "Conferir retenções",
    "Anexar declaração",
    "Emitir recibo",
    "registrar a NFS-e",
];

pub(super) async fn issued_hour(s: &Scene, text: Option<&str>) -> laravel::Result<i64> {
    let entry = approved_entry(s.firm.id, s.admin.id, s.case.id, 35_000).await?;
    let note = Some("Combinar desconto com o sócio");
    let draft = invoicing::create_draft(
        s.firm.id,
        s.client.id,
        &[entry],
        "2027-03-01",
        true,
        None,
        note,
        s.admin.id,
    )
    .await?;
    if let Some(text) = text {
        let item = invoicing::draft_items(s.firm.id, draft, (0, false)).await?.remove(0).id;
        invoicing::set_item_text(s.firm.id, (draft, item), Some(text), s.admin.id).await?;
    }
    s.emit(draft).await?;
    Ok(draft)
}

/// The page's data and the printed page, as one text each.
async fn both(app: &Application, user: &User, invoice: i64) -> [String; 2] {
    let page = app.get(format!("{LIST}/{invoice}/cliente")).acting_as(user).await;
    page.assert_ok();
    let renderer = fake_renderer(app);
    app.get(format!("{LIST}/{invoice}/cliente.pdf"))
        .acting_as(user)
        .await
        .assert_ok();
    let mut props = page.assert_inertia().page().props.clone();
    // The person who reads the page, for its menu.
    props.remove("auth");
    [Value::Object(props).to_string(), renderer.pages().remove(0).html]
}

pub(super) async fn choose_account(s: &Scene) -> laravel::Result<i64> {
    let account = bank_account(s.firm.id, s.admin.id).await?;
    let input = finance::ReceivingInput {
        bank_code: Some("001"),
        branch: Some("1234-5"),
        account_number: Some("998877"),
        pix_key: Some("financeiro@exemplo.adv.br"),
        shown_on_invoices: true,
    };
    finance::set_receiving(s.firm.id, account, input, s.admin.id).await?;
    Ok(account)
}

#[laravel::test]
async fn the_client_reads_both_sides_what_was_done_and_where_to_pay(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    choose_account(&s).await?;
    let document = client_documents::ClientDocument::parse("529.982.247-25").expect("cpf");
    client_documents::save(s.firm.id, s.client.id, &document, Default::default()).await?;
    let invoice = issued_hour(&s, Some("Reunião sobre a contestação")).await?;
    for text in both(&app, &s.admin, invoice).await {
        for shown in [
            s.firm.name.as_str(),
            "Cliente Fatura",
            "CPF 529.982.247-25",
            "Reunião sobre a contestação",
            "financeiro@exemplo.adv.br",
            "998877",
            "1234-5",
        ] {
            // A page escapes the name of the firm, which has an "&".
            let escaped = shown.replace('&', "&amp;");
            assert!(
                text.contains(shown) || text.contains(&escaped),
                "{shown:?} is missing from {text}"
            );
        }
    }
    Ok(())
}

#[laravel::test]
async fn nothing_that_the_firm_wrote_for_itself_reaches_the_client(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    query!("UPDATE firms SET tax_regime='simples_nacional' WHERE id={s.firm.id}")
        .update()
        .await?;
    let invoice = issued_hour(&s, None).await?;
    let mut texts = both(&app, &s.admin, invoice).await.to_vec();
    // The title and the note of the city take their text from here (rule 17).
    let service = query!("SELECT service_description FROM invoices WHERE id={invoice}")
        .scalar::<Encrypted<String>>()
        .await?
        .expect("issued");
    texts.push(service.as_str().to_owned());
    for title in finance::titles(s.firm.id, "receber").await? {
        texts.push(serde_json::to_string(&title)?);
    }
    for text in &texts {
        for internal in INTERNAL {
            assert!(!text.contains(internal), "{internal:?} is in {text}");
        }
    }
    Ok(())
}

#[laravel::test]
async fn a_cancelled_invoice_tells_nobody_to_pay(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    choose_account(&s).await?;
    let invoice = issued_hour(&s, None).await?;
    invoicing::cancel(s.firm.id, invoice, "Emitida por engano", s.admin.id).await?;
    for text in both(&app, &s.admin, invoice).await {
        assert!(!text.contains("998877") && !text.contains("exemplo.adv.br"), "{text}");
    }
    Ok(())
}

#[laravel::test]
async fn a_text_for_the_client_is_written_on_a_draft_only(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let entry = approved_entry(s.firm.id, s.admin.id, s.case.id, 35_000).await?;
    let draft = invoicing::create_draft(
        s.firm.id,
        s.client.id,
        &[entry],
        "2027-03-01",
        false,
        None,
        None,
        s.admin.id,
    )
    .await?;
    let item = invoicing::draft_items(s.firm.id, draft, (0, false)).await?.remove(0).id;
    let path = format!("{LIST}/{draft}/itens/{item}/texto");
    let patch = async |user: &User, text: &str| app.patch(&path).acting_as(user).json(json!({"text":text})).await;
    patch(&s.admin, &"a".repeat(301)).await.assert_invalid(&["text"]);
    patch(&s.admin, "Audiência de conciliação").await.assert_redirect();

    let reader = member_with_permissions(&s.firm, &["finance.view"]).await?;
    patch(&reader, "Outro").await.assert_status(403);
    // Someone who bills without access to the case reads neither the text nor the note.
    let mut case = LegalCase::find_or_fail(s.case.id).await?;
    case.seal(s.admin.id).await?;
    let clerk = member_with_permissions(&s.firm, &["finance.view", "finance.manage", "timesheet.approve"]).await?;
    patch(&clerk, "Outro").await.assert_status(404);
    let page = app.get(LIST).acting_as(&clerk).await;
    assert!(!page.text().contains("Audiência") && !page.text().contains("Nota interna"));
    let page = app.get(LIST).acting_as(&s.admin).await;
    assert!(page.text().contains("Audiência de conciliação"));

    s.emit(draft).await?;
    patch(&s.admin, "Mudou depois").await.assert_status(404);
    Ok(())
}
