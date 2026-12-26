//! One text of an invoice that no key opens (#519): the invoice opens on both sides, and no page or PDF for the client
//! carries the words that are meant for staff.
use super::agreed_fees::scene;
use super::client_document::{choose_account, issued_hour};
use super::client_portal::{open, shown};
use super::*;
use crate::common::encrypted::{PLACEHOLDER, lose, stored};
use crate::common::pdf::fake_renderer;
use app::support::lenient_encrypted::UNAVAILABLE_TO_CLIENT;

const PIX: &str = "financeiro@exemplo.adv.br";

#[laravel::test]
async fn a_lost_line_gets_neutral_words_in_the_portal_and_in_the_pdf(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, id) = Box::pin(shown(&app)).await?;
    let item = query!("SELECT id FROM invoice_items WHERE firm_id={s.firm.id} AND invoice_id={invoice}")
        .scalar::<i64>()
        .await?
        .expect("item");
    lose("invoice_items", "description", item).await?;

    let page = open(&app, &login, &format!("/{id}")).await;
    page.assert_ok();
    let renderer = fake_renderer(&app);
    open(&app, &login, &format!("/{id}/pdf")).await.assert_ok();
    for text in [page.text(), renderer.pages()[0].html.clone()] {
        assert!(text.contains(UNAVAILABLE_TO_CLIENT));
        assert!(text.contains(PIX), "the client can still pay");
        assert!(!text.contains(PLACEHOLDER));
    }
    Ok(())
}

/// Nobody pays to an account that cannot be read, and the words of the notice are no PIX key.
#[laravel::test]
async fn a_lost_pix_key_is_left_out_of_the_invoice(app: Application) -> laravel::Result<()> {
    let s = super::agreed_fees::scene(&app).await?;
    let account = choose_account(&s).await?;
    lose("finance_accounts", "pix_key_encrypted", account).await?;
    let invoice = issued_hour(&s, Some("Reunião sobre a contestação")).await?;

    let page = app
        .get(format!("{}/{invoice}/cliente", super::agreed_fees::LIST))
        .acting_as(&s.admin)
        .await;

    page.assert_ok();
    let payment = page.assert_inertia().prop("payment").expect("payment").to_string();
    assert!(payment.contains("998877"), "{payment}");
    assert!(!payment.contains(PLACEHOLDER) && !payment.contains(PIX), "{payment}");
    Ok(())
}

/// The field of a lost text is empty because of the fault: a save of it as it is takes nothing away.
#[laravel::test]
async fn an_empty_field_takes_no_lost_text_of_a_draft_away(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let entry = approved_entry(s.firm.id, s.admin.id, s.case.id, 35_000).await?;
    let (firm, client, actor) = (s.firm.id, s.client.id, s.admin.id);
    let draft = invoicing::create_draft(firm, client, &[entry], "2027-03-01", false, None, None, actor).await?;
    let item = invoicing::draft_items(firm, draft, (0, false)).await?.remove(0).id;
    let kept = lose("invoice_items", "description", item).await?;
    let path = format!("/erp/financeiro/faturamento/{draft}/itens/{item}/texto");
    let save = async |text: &str| app.patch(&path).acting_as(&s.admin).json(json!({ "text": text })).await;

    for typed in ["", "  ", PLACEHOLDER] {
        save(typed).await.assert_invalid(&["text"]);
        assert_eq!(
            stored("invoice_items", "description", item).await?.as_ref(),
            Some(&kept)
        );
    }

    save("Audiência de conciliação").await.assert_redirect();
    let texts = invoicing::draft_items(firm, draft, (0, false)).await?;
    assert_eq!(texts[0].description, "Audiência de conciliação");
    // A text that can be read goes back to the generic one, as before.
    save("").await.assert_redirect();
    let texts = invoicing::draft_items(firm, draft, (0, false)).await?;
    assert_eq!(texts[0].description, invoicing::GENERIC_SERVICE);
    Ok(())
}
