//! An issued invoice in the portal: the firm's own document for the client, for that client only (#519).
use super::agreed_fees::{LIST, Scene, scene};
use super::client_document::{INTERNAL, choose_account, issued_hour};
use super::*;
use crate::common::finance::{category, invoice_draft_with_expenses};
use crate::common::members::member_with_permissions;
use crate::common::pdf::{change_while_drawing, fake_renderer};
use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::services::agent_runtime::load_cases_told_on_whatsapp;
use app::services::portal;
use laravel::mail::{self, MailFake};
use laravel::testing::TestResponse;

pub(super) const EMAIL: &str = "cliente.fatura@exemplo.com.br";

/// Signs the client in, with the code of the e-mail.
pub(super) async fn sign_in(
    app: &Application,
    admin: &User,
    contact_id: i64,
    email: &str,
) -> laravel::Result<TestResponse> {
    sign_in_at(app, admin, (contact_id, email), "localhost").await
}

pub(super) async fn sign_in_at(
    app: &Application,
    admin: &User,
    (contact_id, email): (i64, &str),
    host: &str,
) -> laravel::Result<TestResponse> {
    let mut contact = Contact::find_or_fail(contact_id).await?;
    laravel::model::update!(contact {
        email: Some(email.to_owned())
    })
    .await?;
    let mail = mail::fake();
    app.post(format!("/erp/crm/contacts/{contact_id}/portal/convite"))
        .acting_as(admin)
        .await
        .assert_redirect();
    app.post("/portal/entrar")
        .header("host", host)
        .form([("email", email)])
        .await;
    DeliverMailOutbox::default().handle().await?;
    let code = login_code(&mail);
    Ok(app
        .post("/portal/codigo")
        .header("host", host)
        .form([("email", email), ("code", code.as_str())])
        .await)
}

fn login_code(mail: &MailFake) -> String {
    let bodies: Vec<String> = mail
        .sent::<OutboxPlainMail>()
        .iter()
        .map(|sent| sent.mailable().body.clone())
        .collect();
    let line = bodies.iter().flat_map(|body| body.lines());
    line.filter_map(|line| line.strip_prefix("Código de acesso: "))
        .next()
        .expect("code")
        .trim()
        .to_owned()
}

pub(super) async fn choose(app: &Application, user: &User, invoice: i64, shown: bool) -> TestResponse {
    app.put(format!("{LIST}/{invoice}/portal"))
        .acting_as(user)
        .json(json!({ "show_in_portal": shown }))
        .await
}

pub(super) async fn public_id(invoice: i64) -> laravel::Result<Option<String>> {
    query!("SELECT public_id FROM portal_invoice_releases WHERE invoice_id={invoice}")
        .scalar::<String>()
        .await
}

pub(super) async fn open(app: &Application, login: &TestResponse, path: &str) -> TestResponse {
    app.get(format!("/portal/faturas{path}")).with_cookies_from(login).await
}

pub(super) async fn rows(app: &Application, login: &TestResponse) -> Vec<Value> {
    let page = open(app, login, "").await;
    page.assert_ok();
    let rows = page
        .assert_inertia()
        .prop("invoices")
        .and_then(Value::as_array)
        .cloned();
    rows.expect("invoices")
}

/// An invoice with bank data, shown to its client, who is signed in.
pub(super) async fn shown(app: &Application) -> laravel::Result<(Scene, TestResponse, i64, String)> {
    let s = scene(app).await?;
    choose_account(&s).await?;
    let login = Box::pin(sign_in(app, &s.admin, s.client.id, EMAIL)).await?;
    let invoice = Box::pin(issued_hour(&s, Some("Reunião sobre a contestação"))).await?;
    choose(app, &s.admin, invoice, true).await.assert_redirect();
    let id = public_id(invoice).await?.expect("shown");
    Ok((s, login, invoice, id))
}

pub(super) async fn draft_of_an_hour(s: &Scene) -> laravel::Result<i64> {
    let entry = approved_entry(s.firm.id, s.admin.id, s.case.id, 35_000).await?;
    let month = "2027-03-01";
    invoicing::create_draft(s.firm.id, s.client.id, &[entry], month, false, None, None, s.admin.id).await
}

/// The client reads the document of the firm, line by line, on the page and in the PDF, and nothing beside it.
#[laravel::test]
async fn the_client_gets_exactly_the_invoice_the_firm_sends(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, id) = Box::pin(shown(&app)).await?;
    query!("INSERT INTO case_billing_configs(firm_id,legal_case_id,mask_rates) VALUES({s.firm.id},{s.case.id},true)")
        .insert()
        .await?;
    let masked = Box::pin(issued_hour(&s, None)).await?;
    choose(&app, &s.admin, masked, true).await.assert_redirect();
    let masked_id = public_id(masked).await?.expect("shown");
    for (invoice, id) in [(invoice, &id), (masked, &masked_id)] {
        let firm = app.get(format!("{LIST}/{invoice}/cliente")).acting_as(&s.admin).await;
        let firm = firm.assert_inertia();
        let page = open(&app, &login, &format!("/{id}")).await;
        page.assert_ok().assert_header("cache-control", "private, no-store");
        let client = page.assert_inertia();
        for key in ["invoice", "items", "parties", "payment"] {
            assert_eq!(client.prop(key), firm.prop(key), "{key}");
        }
        for internal in INTERNAL {
            assert!(!page.text().contains(internal), "{internal:?}");
        }
        assert!(client.prop("portal").is_none() && client.prop("invoice.id").is_none());

        let renderer = fake_renderer(&app);
        app.get(format!("{LIST}/{invoice}/cliente.pdf"))
            .acting_as(&s.admin)
            .await
            .assert_ok();
        let pdf = open(&app, &login, &format!("/{id}/pdf")).await;
        pdf.assert_ok().assert_header("cache-control", "private, no-store");
        let pages = renderer.pages();
        assert_eq!(pages[0].html, pages[1].html);
    }
    let amounts = open(&app, &login, &format!("/{masked_id}")).await;
    assert_eq!(
        amounts.assert_inertia().prop("items.0.amount_cents"),
        Some(&Value::Null)
    );
    Ok(())
}

#[laravel::test]
async fn an_invoice_is_hidden_until_somebody_shows_it_and_a_draft_never_goes_out(
    app: Application,
) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let login = Box::pin(sign_in(&app, &s.admin, s.client.id, EMAIL)).await?;
    let draft = draft_of_an_hour(&s).await?;
    choose(&app, &s.admin, draft, true)
        .await
        .assert_invalid(&["show_in_portal"]);
    s.emit(draft).await?;
    assert!(rows(&app, &login).await.is_empty(), "off by default");

    let reader = member_with_permissions(&s.firm, &["finance.view"]).await?;
    choose(&app, &reader, draft, true).await.assert_forbidden();
    let page = app.get(format!("{LIST}/{draft}/cliente")).acting_as(&reader).await;
    assert_eq!(page.assert_inertia().prop("portal"), Some(&Value::Null));

    choose(&app, &s.admin, draft, true).await.assert_redirect();
    let listed = rows(&app, &login).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["due_on"], "2027-03-31");
    assert_eq!(listed[0]["state"], "aberta");
    let id = public_id(draft).await?.expect("shown");
    choose(&app, &s.admin, draft, false).await.assert_redirect();
    assert!(rows(&app, &login).await.is_empty());
    for path in [format!("/{id}"), format!("/{id}/pdf")] {
        open(&app, &login, &path).await.assert_status(404);
    }
    for act in ["portal.invoice.shown", "portal.invoice.hidden"] {
        app.assert_database_has("portal_audit_logs", json!({ "action": act, "contact_id": s.client.id }))
            .await;
    }
    Ok(())
}

#[laravel::test]
async fn the_list_says_in_plain_words_how_an_invoice_stands(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, id) = Box::pin(shown(&app)).await?;
    app.travel_to("2027-04-02T15:00:00Z".parse::<Timestamp>()?);
    let login_later = Box::pin(sign_in(&app, &s.admin, s.client.id, EMAIL)).await?;
    assert_eq!(rows(&app, &login_later).await[0]["state"], "vencida");
    query!("UPDATE portal_invoice_releases SET released_at=now() WHERE invoice_id={invoice}")
        .update()
        .await?;
    app.travel_to("2027-03-10T15:10:00Z".parse::<Timestamp>()?);
    invoicing::cancel(s.firm.id, invoice, "Emitida por engano", s.admin.id).await?;
    let listed = rows(&app, &login).await;
    assert_eq!(listed[0]["state"], "cancelada");
    let page = open(&app, &login, &format!("/{id}")).await;
    let page_props = page.assert_inertia();
    assert_eq!(page_props.prop("payment"), Some(&Value::Null));
    assert_eq!(page_props.prop("invoice.status"), Some(&json!("cancelada")));
    assert!(!page.text().contains("998877") && !page.text().contains("Emitida por engano"));

    choose(&app, &s.admin, invoice, false).await.assert_redirect();
    choose(&app, &s.admin, invoice, true)
        .await
        .assert_invalid(&["show_in_portal"]);
    Ok(())
}

#[laravel::test]
async fn an_invoice_of_somebody_else_is_a_404(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, id) = Box::pin(shown(&app)).await?;
    let other = create!(Contact::factory() { firm_id: s.firm.id, name: "Outra pessoa" }).await?;
    let other_login = Box::pin(sign_in(&app, &s.admin, other.id, "outra@exemplo.com.br")).await?;
    assert!(rows(&app, &other_login).await.is_empty());
    let unknown = "0".repeat(32);
    for (login, id) in [
        (&other_login, id.as_str()),
        (&login, &invoice.to_string()),
        (&login, "x%27--"),
        (&login, "%00"),
        (&login, unknown.as_str()),
    ] {
        for path in [format!("/{id}"), format!("/{id}/pdf")] {
            open(&app, login, &path).await.assert_status(404);
        }
    }
    let foreign = create!(Firm::factory() {}).await?;
    let found = portal::find_released_invoice(foreign.id, s.client.id, &id).await;
    assert_eq!(found.err().map(|error| error.status().as_u16()), Some(404));

    // Taken back while the PDF is drawn: the file does not leave.
    change_while_drawing(&app, "DELETE FROM portal_invoice_releases WHERE invoice_id=$1", invoice);
    open(&app, &login, &format!("/{id}/pdf")).await.assert_status(404);
    Ok(())
}

#[laravel::test]
async fn an_invoice_with_a_case_in_secrecy_is_never_shown(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, id) = Box::pin(shown(&app)).await?;
    let mut case = LegalCase::find_or_fail(s.case.id).await?;
    // The rule holds without the clean-up.
    laravel::model::update!(case {
        confidentiality_level: "sigiloso".to_owned()
    })
    .await?;
    open(&app, &login, &format!("/{id}")).await.assert_status(404);
    assert!(rows(&app, &login).await.is_empty());
    laravel::model::update!(case {
        confidentiality_level: "normal".to_owned()
    })
    .await?;
    open(&app, &login, &format!("/{id}")).await.assert_ok();

    portal::disable_for_sealed_case(s.firm.id, s.case.id).await?;
    assert!(public_id(invoice).await?.is_none());
    laravel::model::update!(case {
        confidentiality_level: "sigiloso".to_owned()
    })
    .await?;
    choose(&app, &s.admin, invoice, true)
        .await
        .assert_invalid(&["show_in_portal"]);
    assert!(public_id(invoice).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn an_invoice_can_be_issued_and_shown_at_once_or_not_at_all(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let login = Box::pin(sign_in(&app, &s.admin, s.client.id, EMAIL)).await?;
    let category = category(s.firm.id, "honorarios_contratuais").await?;
    let form = json!({
        "category_id": category, "issued_on": "2027-03-10", "due_on": "2027-03-31", "show_in_portal": true
    });
    for secret in [true, false] {
        let level = if secret { "sigiloso" } else { "normal" };
        query!("UPDATE legal_cases SET confidentiality_level={level} WHERE id={s.case.id}")
            .update()
            .await?;
        let draft = draft_of_an_hour(&s).await?;
        let issued = app
            .post(format!("{LIST}/{draft}/emissao"))
            .acting_as(&s.admin)
            .json(form.clone())
            .await;
        let expected = if secret {
            issued.assert_invalid(&["show_in_portal"]);
            "rascunho"
        } else {
            issued.assert_redirect();
            "emitida"
        };
        app.assert_database_has("invoices", json!({ "id": draft, "status": expected }))
            .await;
        assert_eq!(rows(&app, &login).await.len(), usize::from(!secret));
    }
    app.assert_database_has(
        "mail_outbox",
        json!({ "category": "portal_news", "contact_id": s.client.id }),
    )
    .await;
    Ok(())
}

/// Older invoices kept the firm's title of a case without a number beside an expense.
#[laravel::test]
async fn the_title_of_a_case_on_an_old_invoice_stays_in_the_firm(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let login = Box::pin(sign_in(&app, &s.admin, s.client.id, EMAIL)).await?;
    let _receipts = storage::fake(CASE_EXPENSE_RECEIPTS_DISK)?;
    let expense = reimbursable_expense(s.firm.id, s.admin.id, s.case.id, 5_000).await?;
    add_expense_receipt(s.firm.id, expense).await?;
    let draft = invoice_draft_with_expenses(s.firm.id, s.admin.id, s.client.id, &[expense]).await?;
    s.emit(draft).await?;
    query!("SET CONSTRAINTS ALL IMMEDIATE").statement().await?;
    query!("ALTER TABLE invoice_items DISABLE TRIGGER USER")
        .statement()
        .await?;
    query!("UPDATE invoice_items SET case_number_snapshot='Título interno da causa' WHERE invoice_id={draft}")
        .update()
        .await?;
    query!("ALTER TABLE invoice_items ENABLE TRIGGER USER")
        .statement()
        .await?;
    choose(&app, &s.admin, draft, true).await.assert_redirect();
    let id = public_id(draft).await?.expect("shown");
    let page = open(&app, &login, &format!("/{id}")).await;
    page.assert_ok();
    assert!(!page.text().contains("Título interno"));
    assert_eq!(page.assert_inertia().prop("items.0.amount_cents"), Some(&json!("5000")));
    Ok(())
}

#[laravel::test]
async fn a_client_who_loses_the_portal_keeps_no_invoice_in_it(app: Application) -> laravel::Result<()> {
    let (s, _, invoice, id) = Box::pin(shown(&app)).await?;
    portal::revoke_access(s.firm.id, s.client.id, s.admin.id, None, None).await?;
    assert!(public_id(invoice).await?.is_none());
    let found = portal::find_released_invoice(s.firm.id, s.client.id, &id).await;
    assert!(found.is_err());
    Ok(())
}

/// As for documents: whoever takes over the case, or the contact, gets no invoice of the client before.
#[laravel::test]
async fn a_new_client_of_the_case_inherits_no_invoice(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, id) = Box::pin(shown(&app)).await?;
    let other =
        create!(Contact::factory() { firm_id: s.firm.id, name: "Outra pessoa", contact_type: "client" }).await?;
    let merged = app
        .post(format!("/erp/crm/contatos/{}/mesclar", s.client.id))
        .acting_as(&s.admin)
        .json(json!({ "target_contact_id": other.id }))
        .await;
    merged.assert_invalid(&["target_contact_id"]);
    open(&app, &login, &format!("/{id}")).await.assert_ok();

    app.put(format!("/erp/juridico/cases/{}", s.case.id))
        .acting_as(&s.admin)
        .json(json!({
            "case_type": "judicial", "status": "active", "title": s.case.title, "contact_id": other.id
        }))
        .await
        .assert_redirect();
    assert!(public_id(invoice).await?.is_none());
    open(&app, &login, &format!("/{id}")).await.assert_status(404);
    let other_login = Box::pin(sign_in(&app, &s.admin, other.id, "outra@exemplo.com.br")).await?;
    assert!(rows(&app, &other_login).await.is_empty());
    app.assert_database_has(
        "portal_audit_logs",
        json!({ "action": "portal.invoice.release_ended", "contact_id": s.client.id }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn the_assistant_learns_nothing_from_an_invoice(app: Application) -> laravel::Result<()> {
    let (s, _, invoice, _) = Box::pin(shown(&app)).await?;
    query!("UPDATE legal_cases SET portal_enabled=true, confidentiality_level='normal' WHERE id={s.case.id}")
        .update()
        .await?;
    let with_invoice = load_cases_told_on_whatsapp(s.firm.id, s.client.id).await?;
    choose(&app, &s.admin, invoice, false).await.assert_redirect();
    let without = load_cases_told_on_whatsapp(s.firm.id, s.client.id).await?;
    assert_eq!(with_invoice.len(), 1);
    assert_eq!(format!("{with_invoice:?}"), format!("{without:?}"));
    Ok(())
}

/// A client who paid a part reads what is left, at the list and above the invoice.
#[laravel::test]
async fn a_partly_paid_invoice_says_what_is_left(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, id) = Box::pin(shown(&app)).await?;
    assert_eq!(rows(&app, &login).await[0]["open_cents"], Value::Null);
    let (title, account) = query!(
        "SELECT i.receivable_title_id, a.id FROM invoices i JOIN finance_accounts a ON a.firm_id=i.firm_id
         WHERE i.id={invoice} AND a.shown_on_invoices"
    )
    .select_one_as::<(i64, i64)>()
    .await?
    .expect("title and account");
    let payment = finance::NewSettlement {
        account_id: account,
        principal_cents: 10_000,
        acrescimo_cents: 0,
        desconto_cents: 0,
        paid_on: "2027-03-10",
        created_by: s.member,
        audit_user_id: s.admin.id,
    };
    finance::settle_title(s.firm.id, title, payment).await?;
    let row = rows(&app, &login).await.remove(0);
    let total: i64 = row["net_cents"].as_str().expect("total").parse().expect("cents");
    let left = json!((total - 10_000).to_string());
    assert_eq!((&row["state"], &row["open_cents"]), (&json!("aberta"), &left));
    let page = open(&app, &login, &format!("/{id}")).await;
    let standing = page.assert_inertia().prop("standing").cloned();
    assert_eq!(standing, Some(json!({ "state": "aberta", "open_cents": left })));
    Ok(())
}

/// The client of an invoice need not be the client of its case. Sealing the case takes the invoice back, and the e-mail
/// that still waits for that person asks once more before it leaves.
#[laravel::test]
async fn a_waiting_notice_about_an_invoice_taken_back_never_leaves(app: Application) -> laravel::Result<()> {
    let _queue = laravel::queue::fake();
    let s = scene(&app).await?;
    Box::pin(sign_in(&app, &s.admin, s.client.id, EMAIL)).await?;
    let mail = mail::fake();
    let news = || {
        let sent = mail.sent::<OutboxPlainMail>();
        sent.iter()
            .filter(|sent| sent.mailable().subject.starts_with("Novidade"))
            .count()
    };
    let kept = Box::pin(issued_hour(&s, None)).await?;
    choose(&app, &s.admin, kept, true).await.assert_redirect();
    DeliverMailOutbox::default().handle().await?;
    assert_eq!(news(), 1, "a true notice leaves");
    app.travel(laravel::time::ToSpan::minutes(11));

    let invoice = Box::pin(issued_hour(&s, None)).await?;
    choose(&app, &s.admin, invoice, true).await.assert_redirect();
    let other = create!(Contact::factory() { firm_id: s.firm.id, name: "Cliente do processo" }).await?;
    query!("UPDATE legal_cases SET contact_id={other.id} WHERE id={s.case.id}")
        .update()
        .await?;
    portal::disable_for_sealed_case(s.firm.id, s.case.id).await?;
    let waiting = json!({ "category": "portal_news", "contact_id": s.client.id, "status": "pending" });
    app.assert_database_has("mail_outbox", waiting).await;
    DeliverMailOutbox::default().handle().await?;
    assert_eq!(news(), 1);
    let stopped = json!({ "category": "portal_news", "contact_id": s.client.id, "status": "cancelled" });
    app.assert_database_has("mail_outbox", stopped).await;
    Ok(())
}
