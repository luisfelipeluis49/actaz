//! Which cases staff can release, and to whom they become visible (#519, ADR 0058).

use app::mail::OutboxPlainMail;
use app::models::{Contact, DocumentRequirement, Firm, LegalCase, User};
use app::services::agent_runtime::{CaseAccess, load_cases_told_on_whatsapp, resolve_case_for_portal};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::{
    deliver_outbox, invite_contact, login_portal, new_case_through_the_erp, release_case, request_document,
    setup_fixture, upload_file,
};

/// Whether the client signed in as `login` finds the case on the home page, and can open it.
async fn sees_case(app: &Application, login: &TestResponse, case_id: i64) -> (bool, bool) {
    let home = app.get("/portal").with_cookies_from(login).await;
    home.assert_ok();
    let listed = home.assert_inertia().prop("cases").is_some_and(|cases| {
        cases
            .as_array()
            .is_some_and(|cases| cases.iter().any(|case| case["id"] == case_id))
    });
    let page = app
        .get(format!("/portal/processos/{case_id}"))
        .with_cookies_from(login)
        .await;
    if page.status().as_u16() != 200 {
        page.assert_status(404);
        return (listed, false);
    }
    (listed, true)
}

#[laravel::test]
async fn a_new_case_is_confidencial_and_its_client_sees_it_once_released(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, contact, _) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    let _queue = queue::fake();
    invite_contact(&app, &admin, &contact).await;
    let login = login_portal(&app, &mail, "ana@cliente.com.br").await;

    let case_id = Box::pin(new_case_through_the_erp(&app, &admin, contact.id)).await?;
    let legal_case = LegalCase::find_or_fail(case_id).await?;
    assert_eq!(legal_case.confidentiality_level, "confidencial");
    assert_eq!(sees_case(&app, &login, case_id).await, (false, false), "not released");
    let access = resolve_case_for_portal(firm.id, case_id).await?;
    assert!(matches!(access, CaseAccess::NotFound));

    release_case(&app, &admin, case_id, true).await.assert_redirect();
    assert_eq!(sees_case(&app, &login, case_id).await, (true, true));
    let for_assistant = load_cases_told_on_whatsapp(firm.id, contact.id).await?;
    assert!(for_assistant.is_empty(), "only cases of the level normal (ADR 0060)");

    let requirement_id = Box::pin(request_document(&app, &admin, &legal_case)).await?;
    upload_file(&app, &login, requirement_id)
        .await
        .assert_redirect_to(format!("/portal/processos/{case_id}"));

    release_case(&app, &admin, case_id, false).await.assert_redirect();
    assert_eq!(sees_case(&app, &login, case_id).await, (false, false), "withdrawn");
    upload_file(&app, &login, requirement_id).await.assert_status(404);
    Ok(())
}

/// A second client, signed in to the portal of `firm`.
async fn sign_in_another_client(
    app: &Application,
    mail: &MailFake,
    admin: &User,
    firm: &Firm,
) -> laravel::Result<TestResponse> {
    let other = create!(Contact::factory() {
        firm_id: firm.id,
        name: "Bruno Outro Cliente",
        email: Some("bruno@cliente.com.br".to_string()),
    })
    .await?;
    invite_contact(app, admin, &other).await;
    Ok(login_portal(app, mail, "bruno@cliente.com.br").await)
}

#[laravel::test]
async fn a_released_case_is_a_404_for_everybody_but_its_own_client(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    let _queue = queue::fake();
    invite_contact(&app, &admin, &contact).await;
    let own = login_portal(&app, &mail, "ana@cliente.com.br").await;
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    let requirement_id = Box::pin(request_document(&app, &admin, &legal_case)).await?;
    assert_eq!(sees_case(&app, &own, legal_case.id).await, (true, true));

    let same_firm = Box::pin(sign_in_another_client(&app, &mail, &admin, &firm)).await?;
    assert_eq!(sees_case(&app, &same_firm, legal_case.id).await, (false, false));
    upload_file(&app, &same_firm, requirement_id).await.assert_status(404);

    app.post(format!("/erp/crm/contacts/{}/portal/suspender", contact.id))
        .acting_as(&admin)
        .await
        .assert_redirect();
    for path in ["/portal".to_owned(), format!("/portal/processos/{}", legal_case.id)] {
        app.get(path)
            .with_cookies_from(&own)
            .await
            .assert_redirect_to("/portal/entrar");
    }
    upload_file(&app, &own, requirement_id)
        .await
        .assert_redirect_to("/portal/entrar");
    let requirement = DocumentRequirement::find_or_fail(requirement_id).await?;
    assert!(requirement.vault_document_id.is_none());
    Ok(())
}

#[laravel::test]
async fn a_client_of_another_firm_never_reaches_the_case(app: Application) -> laravel::Result<()> {
    let (_, admin, _, firm_b, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    let foreign = create!(Contact::factory() { firm_id: firm_b.id, name: "Cliente do outro escritório" }).await?;

    let own_firm = LegalCase::find_released_to_client(legal_case.firm_id, contact.id, legal_case.id).await;
    assert!(own_firm.is_ok());
    for (firm_id, contact_id) in [
        (firm_b.id, foreign.id),
        (firm_b.id, contact.id),
        (legal_case.firm_id, foreign.id),
    ] {
        let found = LegalCase::find_released_to_client(firm_id, contact_id, legal_case.id).await;
        assert_eq!(found.err().map(|error| error.status().as_u16()), Some(404));
    }
    Ok(())
}

#[laravel::test]
async fn a_case_in_secrecy_cannot_be_released_and_secrecy_ends_a_release(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &contact).await;
    let login = login_portal(&app, &mail, "ana@cliente.com.br").await;
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    assert_eq!(sees_case(&app, &login, legal_case.id).await, (true, true));

    app.put(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&admin)
        .json(json!({
            "case_type": "judicial",
            "status": "active",
            "title": "Ação Indenizatória",
            "contact_id": contact.id,
            "is_sealed": true,
        }))
        .await
        .assert_redirect();
    let secret = LegalCase::find_or_fail(legal_case.id).await?;
    assert_eq!(secret.confidentiality_level, "sigiloso");
    assert!(!secret.portal_enabled, "secrecy withdraws the release");
    assert_eq!(sees_case(&app, &login, secret.id).await, (false, false));
    release_case(&app, &admin, secret.id, true)
        .await
        .assert_invalid(&["portal_enabled"]);

    let for_assistant = load_cases_told_on_whatsapp(firm.id, contact.id).await?;
    assert!(for_assistant.is_empty());
    Ok(())
}

/// The database refuses the release of a sealed case; one that is only marked `sigiloso` shows nothing either.
#[laravel::test]
async fn a_sigiloso_case_shows_nothing_even_with_the_release_on(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, _, contact, mut legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &contact).await;
    let login = login_portal(&app, &mail, "ana@cliente.com.br").await;
    update!(legal_case {
        portal_enabled: true,
        confidentiality_level: "sigiloso".to_owned()
    })
    .await?;
    assert_eq!(sees_case(&app, &login, legal_case.id).await, (false, false));
    Ok(())
}

/// The database keeps `strict_seal` together with `is_sealed`. The rule does not rely on that.
#[laravel::test]
async fn a_strict_seal_alone_keeps_a_case_from_the_client(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &contact).await;
    let login = login_portal(&app, &mail, "ana@cliente.com.br").await;
    release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
    assert_eq!(sees_case(&app, &login, legal_case.id).await, (true, true));

    db::query!("ALTER TABLE legal_cases DROP CONSTRAINT legal_cases_strict_seal_needs_seal")
        .statement()
        .await?;
    db::query!("UPDATE legal_cases SET strict_seal = true WHERE id = {legal_case.id}")
        .update()
        .await?;
    let strict = LegalCase::find_or_fail(legal_case.id).await?;
    assert!(strict.portal_enabled && !strict.is_sealed && strict.confidentiality_level != "sigiloso");
    assert!(!strict.can_be_released_to_client() && !strict.is_released_to_client());
    assert_eq!(sees_case(&app, &login, legal_case.id).await, (false, false));
    Ok(())
}

pub(super) fn request_mails(mail: &MailFake) -> Vec<String> {
    mail.sent::<OutboxPlainMail>()
        .iter()
        .map(|sent| sent.mailable())
        .filter(|mail| mail.subject.starts_with("Solicitação de documento"))
        .map(|mail| mail.body.clone())
        .collect()
}

#[laravel::test]
async fn requests_made_before_the_release_are_told_once_with_the_release(app: Application) -> laravel::Result<()> {
    let (_, admin, _, _, _, contact, legal_case) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    let _queue = queue::fake();
    invite_contact(&app, &admin, &contact).await;
    Box::pin(request_document(&app, &admin, &legal_case)).await?;
    Box::pin(request_document(&app, &admin, &legal_case)).await?;
    deliver_outbox().await?;
    assert!(request_mails(&mail).is_empty(), "the link would answer 404");

    for _ in 0..2 {
        release_case(&app, &admin, legal_case.id, true).await.assert_redirect();
        deliver_outbox().await?;
    }
    let bodies = request_mails(&mail);
    assert_eq!(bodies.len(), 1, "one e-mail for both requests, and only once");
    assert!(bodies[0].ends_with("/portal"), "{}", bodies[0]);
    Ok(())
}
