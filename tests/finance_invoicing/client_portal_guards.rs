//! Invoices in the portal: what staff read, several cases on one invoice, and what another firm's address gives (#519).
use super::agreed_fees::{LIST, Scene, scene};
use super::client_document::issued_hour;
use super::client_portal::{EMAIL, choose, draft_of_an_hour, open, public_id, rows, shown, sign_in, sign_in_at};
use super::*;
use crate::common::finance::category;
use crate::common::pdf::fake_renderer;
use crate::common::second_connection::{commit, hold, own_pid, second, until_it_waits};
use crate::common::second_firm::create_firm_b_with_admin;
use app::models::PortalAccess;
use app::services::lgpd_requests::export::build_contact_export_package;
use app::services::portal;
use laravel::testing::TestResponse;

/// Shows an invoice, and what staff then read on its page: the answer of the server and the choice.
async fn show_and_read(app: &Application, s: &Scene, invoice: i64) -> (String, Value) {
    let saved = choose(app, &s.admin, invoice, true).await;
    saved.assert_redirect();
    let page = app
        .get(format!("{LIST}/{invoice}/cliente"))
        .acting_as(&s.admin)
        .with_cookies_from(&saved)
        .await;
    let page = page.assert_inertia();
    let status = page.prop("status").and_then(Value::as_str).unwrap_or_default();
    (status.to_owned(), page.prop("portal").cloned().expect("choice"))
}

#[laravel::test]
async fn staff_read_whether_the_client_hears_of_the_invoice(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let invoice = Box::pin(issued_hour(&s, None)).await?;
    let (status, choice) = show_and_read(&app, &s, invoice).await;
    assert!(status.contains("O cliente ainda não foi avisado"), "{status:?}");
    assert!(choice["shown_since"].is_string());
    assert_eq!(choice["client_has_access"], false, "never invited");
    choose(&app, &s.admin, invoice, false).await.assert_redirect();

    Box::pin(sign_in(&app, &s.admin, s.client.id, EMAIL)).await?;
    let (status, choice) = show_and_read(&app, &s, invoice).await;
    assert!(status.contains("O aviso vai por e-mail"), "{status:?}");
    assert_eq!(choice["client_has_access"], true);
    portal::suspend_access(s.firm.id, s.client.id, s.admin.id, None, None).await?;
    let (_, choice) = show_and_read(&app, &s, invoice).await;
    assert_eq!(choice["client_has_access"], false, "suspended");
    let access = PortalAccess::find_for_contact(s.firm.id, s.client.id).await?;
    assert_eq!(access.expect("access").status, "suspenso");
    Ok(())
}

#[laravel::test]
async fn the_list_of_invoices_says_what_became_of_the_notice(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = draft_of_an_hour(&s).await?;
    let issued = issue_and_show(&app, &s, draft).await?;
    issued.assert_redirect();
    let page = app.get(LIST).acting_as(&s.admin).with_cookies_from(&issued).await;
    let status = page.assert_inertia().prop("status").cloned().unwrap_or_default();
    let status = status.as_str().unwrap_or_default();
    assert!(
        status.starts_with("Fatura emitida e liberada no portal.") && status.contains("ainda não foi avisado"),
        "{status:?}"
    );
    Ok(())
}

async fn issue_and_show(app: &Application, s: &Scene, draft: i64) -> laravel::Result<TestResponse> {
    let category = category(s.firm.id, "honorarios_contratuais").await?;
    let form = json!({
        "category_id": category, "issued_on": "2027-03-10", "due_on": "2027-03-31", "show_in_portal": true
    });
    let path = format!("{LIST}/{draft}/emissao");
    Ok(app.post(path).acting_as(&s.admin).json(form).await)
}

/// Seals a case with the form of the case.
async fn seal(app: &Application, s: &Scene, case: &LegalCase) {
    app.put(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&s.admin)
        .json(json!({
            "case_type": "judicial", "status": "active", "title": case.title, "contact_id": s.client.id,
            "is_sealed": true
        }))
        .await
        .assert_redirect();
}

#[laravel::test]
async fn one_secret_case_among_several_keeps_the_whole_invoice_back(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let login = Box::pin(sign_in(&app, &s.admin, s.client.id, EMAIL)).await?;
    let second = create!(LegalCase::factory() {
        firm_id: s.firm.id, contact_id: Some(s.client.id), responsible_user_id: Some(s.admin.id)
    })
    .await?;
    let mut entries = Vec::new();
    for case in [&s.case, &second] {
        entries.push(approved_entry(s.firm.id, s.admin.id, case.id, 35_000).await?);
    }
    let month = "2027-03-01";
    let invoice =
        invoicing::create_draft(s.firm.id, s.client.id, &entries, month, false, None, None, s.admin.id).await?;
    s.emit(invoice).await?;
    choose(&app, &s.admin, invoice, true).await.assert_redirect();
    let id = public_id(invoice).await?.expect("shown");
    open(&app, &login, &format!("/{id}")).await.assert_ok();

    seal(&app, &s, &second).await;
    assert!(public_id(invoice).await?.is_none());
    assert!(rows(&app, &login).await.is_empty());
    for path in [format!("/{id}"), format!("/{id}/pdf")] {
        open(&app, &login, &path).await.assert_status(404);
    }
    let refused = choose(&app, &s.admin, invoice, true).await;
    refused.assert_invalid(&["show_in_portal"]);
    let reason = refused.json()["errors"]["show_in_portal"].to_string();
    assert!(
        reason.contains("segredo de justiça") && !reason.contains("desmarcada"),
        "{reason}"
    );
    Ok(())
}

#[laravel::test]
async fn the_issue_of_a_secret_case_says_how_to_go_on(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = draft_of_an_hour(&s).await?;
    query!("UPDATE legal_cases SET confidentiality_level='sigiloso' WHERE id={s.case.id}")
        .update()
        .await?;
    let refused = issue_and_show(&app, &s, draft).await?;
    refused.assert_invalid(&["show_in_portal"]);
    let reason = refused.json()["errors"]["show_in_portal"].to_string();
    assert!(
        reason.contains("Ela pode ser emitida com a opção de mostrar no portal desmarcada."),
        "{reason}"
    );
    Ok(())
}

#[laravel::test]
async fn the_address_of_another_firm_shows_no_invoice(app: Application) -> laravel::Result<()> {
    let (_, login, _, id) = Box::pin(shown(&app)).await?;
    let mut other = create!(Firm::factory() {}).await?;
    laravel::model::update!(other {
        domain: Some("outro-escritorio.test".to_owned())
    })
    .await?;
    let _renderer = fake_renderer(&app);
    for path in [
        "/portal/faturas".to_owned(),
        format!("/portal/faturas/{id}"),
        format!("/portal/faturas/{id}/pdf"),
    ] {
        app.get(&path)
            .header("host", "outro-escritorio.test")
            .with_cookies_from(&login)
            .await
            .assert_redirect_to("/portal/entrar");
        app.get(&path).with_cookies_from(&login).await.assert_ok();
    }
    Ok(())
}

/// A client of another firm, signed in at the address of their own firm, gets the uniform answer.
#[laravel::test]
async fn a_client_of_another_firm_gets_the_same_404_for_an_invoice(app: Application) -> laravel::Result<()> {
    let (s, _, _, id) = Box::pin(shown(&app)).await?;
    let (firm, admin) = create_firm_b_with_admin().await?;
    assert_ne!(firm.id, s.firm.id);
    let host = "firm-b.test";
    let contact = create!(Contact::factory() { firm_id: firm.id }).await?;
    let client = (contact.id, "cliente.b@exemplo.com.br");
    let login = Box::pin(sign_in_at(&app, &admin, client, host)).await?;
    let _renderer = fake_renderer(&app);
    let open = async |path: String| app.get(path).header("host", host).with_cookies_from(&login).await;
    let list = open("/portal/faturas".to_owned()).await;
    list.assert_ok();
    assert_eq!(list.assert_inertia().prop("invoices"), Some(&json!([])));
    for path in [format!("/portal/faturas/{id}"), format!("/portal/faturas/{id}/pdf")] {
        open(path).await.assert_status(404);
    }
    Ok(())
}

/// A payment that was entered by mistake and taken back leaves the invoice as it was.
#[laravel::test]
async fn a_reversed_part_payment_is_owed_again(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, _) = Box::pin(shown(&app)).await?;
    let before = rows(&app, &login).await.remove(0);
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
    assert!(rows(&app, &login).await[0]["open_cents"].is_string());
    let settlement = query!("SELECT max(id) FROM finance_title_settlements WHERE title_id={title}")
        .scalar::<i64>()
        .await?
        .expect("payment");
    finance::undo_title_settlement(s.firm.id, settlement, s.member, s.admin.id, "2027-03-10").await?;
    assert_eq!(rows(&app, &login).await[0], before);
    assert_eq!(before["open_cents"], Value::Null);
    Ok(())
}

/// The copy of the person's data lists what is stored for them, also while a case in secrecy hides it.
#[laravel::test]
async fn the_copy_of_the_client_data_lists_the_invoices_shown(app: Application) -> laravel::Result<()> {
    let (s, login, invoice, _) = Box::pin(shown(&app)).await?;
    let hidden = Box::pin(issued_hour(&s, None)).await?;
    query!("UPDATE legal_cases SET confidentiality_level='sigiloso' WHERE id={s.case.id}")
        .update()
        .await?;
    assert!(rows(&app, &login).await.is_empty());
    let package = build_contact_export_package(s.firm.id, s.client.id).await?;
    let package = serde_json::to_value(&package)?;
    let listed = package["portal"]["invoices"].as_array().expect("invoices");
    let number = async |id: i64| {
        query!("SELECT invoice_number FROM invoices WHERE id={id}")
            .scalar::<String>()
            .await
    };
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["number"].as_str(), number(invoice).await?.as_deref());
    assert_ne!(listed[0]["number"].as_str(), number(hidden).await?.as_deref());
    assert_eq!(
        (&listed[0]["state"], &listed[0]["due_on"]),
        (&json!("aberta"), &json!("2027-03-31"))
    );
    Ok(())
}

/// A save of a case holds the firm and then wants the case. Whoever waits for the firm must not hold the case already.
async fn assert_firm_first(
    app: &Application,
    s: &Scene,
    act: impl Future<Output = TestResponse>,
) -> laravel::Result<()> {
    let pid = own_pid().await?;
    commit(db::default_connection()?).await?;
    hold("firms", s.firm.id).await?;
    let other = async {
        until_it_waits(pid).await?;
        hold("legal_cases", s.case.id).await?;
        commit(second()?).await
    };
    let (answer, other) = tokio::join!(act, other);
    other?;
    answer.assert_redirect();
    app.assert_database_has("portal_invoice_releases", json!({ "firm_id": s.firm.id }))
        .await;
    Ok(())
}

#[laravel::test]
async fn showing_an_invoice_takes_the_firm_before_the_cases(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let invoice = Box::pin(issued_hour(&s, None)).await?;
    Box::pin(assert_firm_first(&app, &s, choose(&app, &s.admin, invoice, true))).await
}

#[laravel::test]
async fn issuing_and_showing_takes_the_firm_before_the_cases(app: Application) -> laravel::Result<()> {
    let s = scene(&app).await?;
    let draft = draft_of_an_hour(&s).await?;
    let issue = async { issue_and_show(&app, &s, draft).await.expect("answer") };
    Box::pin(assert_firm_first(&app, &s, issue)).await
}
