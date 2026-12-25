//! A deadline whose publication went to another case may be another person's matter (#519): the client of its case does
//! not see it until somebody confirms it, and never learns about the move.

use super::visibility::enable_case_portal;
use super::*;
use app::models::{Deadline, Publication, PublicationDeadline};
use app::services::agent_runtime::load_portal_visible_cases_for_contact;
use laravel::mail;
use laravel::testing::prelude::*;
use laravel::time::civil::date;

struct Released {
    admin: User,
    contact: Contact,
    case: LegalCase,
    other: LegalCase,
    publication: Publication,
    deadline: Deadline,
}

/// A case released to its client, with a released deadline made from a publication.
async fn released(app: &Application) -> laravel::Result<(Released, TestResponse)> {
    let (firm, admin, _, _, _, contact, case) = setup_fixture().await?;
    let mail = mail::fake();
    let other = create!(LegalCase::factory() { firm_id: firm.id, title: "Outro Processo Reservado" }).await?;
    let publication = create!(Publication::factory() { firm_id: firm.id, legal_case_id: Some(case.id) }).await?;
    let deadline = create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        title: "Contestação do cliente",
        fatal_deadline: date(2026, 12, 21),
        portal_visible: true,
    })
    .await?;
    create!(PublicationDeadline {
        firm_id: firm.id,
        publication_id: publication.id,
        deadline_id: deadline.id,
    })
    .await?;
    enable_case_portal(app, &admin, &contact, case.id).await;
    let login = login_portal(app, &mail, "ana@cliente.com.br").await;
    let released = Released {
        admin,
        contact,
        case,
        other,
        publication,
        deadline,
    };
    Ok((released, login))
}

async fn move_publication(app: &Application, r: &Released) {
    app.post(format!("/erp/juridico/publicacoes/{}/processo", r.publication.id))
        .acting_as(&r.admin)
        .json(json!({ "legal_case_id": r.other.id, "seen_deadlines": [r.deadline.id] }))
        .await
        .assert_redirect();
}

async fn portal_text(app: &Application, r: &Released, login: &TestResponse) -> String {
    let response = app
        .get(format!("/portal/processos/{}", r.case.id))
        .with_cookies_from(login)
        .await;
    response.assert_ok();
    response.text()
}

/// What the assistant may tell the client about the deadlines of the case.
async fn assistant_titles(r: &Released) -> laravel::Result<Vec<String>> {
    let cases = load_portal_visible_cases_for_contact(r.case.firm_id, r.contact.id).await?;
    Ok(cases.into_iter().flat_map(|c| c.deadlines).map(|d| d.title).collect())
}

fn release(app: &Application, r: &Released, visible: bool) -> impl Future<Output = TestResponse> {
    let path = format!("/erp/juridico/cases/{}/prazos/{}/portal", r.case.id, r.deadline.id);
    app.put(path)
        .acting_as(&r.admin)
        .from(&format!("/erp/juridico/cases/{}", r.case.id))
        .json(json!({ "portal_visible": visible }))
        .into_future()
}

async fn confirm(app: &Application, r: &Released) {
    app.post(format!(
        "/erp/juridico/prazos/{}/publicacao-movida/conferencia",
        r.deadline.id
    ))
    .acting_as(&r.admin)
    .await
    .assert_redirect();
}

#[laravel::test]
async fn the_release_is_held_back_until_somebody_confirms_the_deadline(app: Application) -> laravel::Result<()> {
    let (r, login) = released(&app).await?;
    assert!(portal_text(&app, &r, &login).await.contains("Contestação do cliente"));
    assert_eq!(assistant_titles(&r).await?, ["Contestação do cliente"]);

    move_publication(&app, &r).await;

    let shown = portal_text(&app, &r, &login).await;
    assert!(!shown.contains("Contestação do cliente"), "{shown}");
    assert!(!shown.contains("movida") && !shown.contains("Outro Processo Reservado"));
    assert!(assistant_titles(&r).await?.is_empty());
    // The flag stays as staff set it, and it cannot be used to get around the hold.
    assert!(Deadline::find_or_fail(r.deadline.id).await?.portal_visible);
    release(&app, &r, true)
        .await
        .assert_invalid_messages(&[("portal_visible", "Confira o prazo antes de liberar.")]);
    app.get(format!("/erp/juridico/cases/{}", r.case.id))
        .acting_as(&r.admin)
        .await
        .assert_inertia()
        .equals("deadlines.0.portal_held", true);

    confirm(&app, &r).await;

    assert!(portal_text(&app, &r, &login).await.contains("Contestação do cliente"));
    assert_eq!(assistant_titles(&r).await?, ["Contestação do cliente"]);
    Ok(())
}

#[laravel::test]
async fn confirming_does_not_release_what_staff_hid_meanwhile(app: Application) -> laravel::Result<()> {
    let (r, login) = released(&app).await?;
    move_publication(&app, &r).await;
    release(&app, &r, false).await.assert_redirect();

    confirm(&app, &r).await;

    assert!(!portal_text(&app, &r, &login).await.contains("Contestação do cliente"));
    assert!(assistant_titles(&r).await?.is_empty());
    Ok(())
}
