//! What was published for the client of a case never reaches the next client (#519).

use app::models::case_act_explanation::CaseActExplanation;
use app::models::{Contact, PortalAccess};
use app::services::agent_runtime::load_portal_visible_cases_for_contact;
use app::services::case_act_explanations::export_for_contact;
use app::services::lgpd_requests::export::restricted_counts;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;

use super::workflow::{portal_explanations, post_approve, seed_simple_draft};
use super::{CaseFixture, app_with_gemini, login_portal_client, seed_open_case_with_publication};

const FOR_THE_FIRST: &str = "Texto escrito para a primeira cliente.";
const SUMMARY: &str = "Resumo para a primeira cliente.";

async fn release(app: &Application, fix: &CaseFixture, summary: Option<&str>) {
    app.put(format!("/erp/juridico/cases/{}/portal", fix.legal_case.id))
        .acting_as(&fix.admin)
        .json(json!({ "portal_enabled": true, "portal_status_summary": summary }))
        .await
        .assert_redirect();
}

/// Gives the case to another contact, as staff do, and makes that contact the client of the fixture. The queue must be
/// faked: saving an open case also starts the search index, which would ask the model provider.
async fn change_client(app: &Application, fix: &mut CaseFixture) -> laravel::Result<()> {
    let next = create!(Contact::factory() {
        firm_id: fix.firm.id,
        name: "Bruno Novo Cliente",
        email: Some("bruno.novo@example.test".to_string()),
    })
    .await?;
    app.put(format!("/erp/juridico/cases/{}", fix.legal_case.id))
        .acting_as(&fix.admin)
        .json(json!({
            "case_type": "judicial",
            "status": "active",
            "title": fix.legal_case.title,
            "contact_id": next.id,
        }))
        .await
        .assert_redirect();
    fix.contact = next;
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn the_next_client_reads_nothing_that_was_published_for_the_former_one(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let mut fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let draft = seed_simple_draft(&fix).await?;
    let (firm_id, case_id) = (fix.firm.id, fix.legal_case.id);
    let former_login = login_portal_client(&app, &fix).await?;
    release(&app, &fix, Some(SUMMARY)).await;
    post_approve(&app, &fix, draft.id, FOR_THE_FIRST, true, draft.revision).await;
    assert_eq!(portal_explanations(&app, &former_login, case_id).await.len(), 1);

    Box::pin(change_client(&app, &mut fix)).await?;
    release(&app, &fix, None).await;
    let login = login_portal_client(&app, &fix).await?;
    let page = app
        .get(format!("/portal/processos/{case_id}"))
        .with_cookies_from(&login)
        .await;
    page.assert_ok();
    let html = page.text();
    assert!(!html.contains(FOR_THE_FIRST) && !html.contains(SUMMARY));
    assert!(portal_explanations(&app, &login, case_id).await.is_empty());
    let for_assistant = load_portal_visible_cases_for_contact(firm_id, fix.contact.id).await?;
    assert_eq!(for_assistant.len(), 1);
    assert!(for_assistant[0].movements.is_empty() && for_assistant[0].portal_status_summary.is_none());
    app.get(format!("/portal/processos/{case_id}"))
        .with_cookies_from(&former_login)
        .await
        .assert_status(404);

    // Even a row that stayed published by mistake is not shown to somebody it was not written for.
    let mut row = CaseActExplanation::find_or_fail(draft.id).await?;
    assert!(!row.portal_visible);
    update!(row { portal_visible: true }).await?;
    assert!(portal_explanations(&app, &login, case_id).await.is_empty());
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn an_explanation_approved_again_belongs_to_the_next_client(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let mut fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let draft = seed_simple_draft(&fix).await?;
    let former = fix.contact.id;
    post_approve(&app, &fix, draft.id, FOR_THE_FIRST, true, draft.revision).await;
    Box::pin(change_client(&app, &mut fix)).await?;
    release(&app, &fix, None).await;

    let url = format!(
        "/erp/juridico/cases/{}/explicacoes/{}/aprovar",
        fix.legal_case.id, draft.id
    );
    app.post(&url)
        .acting_as(&fix.admin)
        .json(json!({ "approved_text": "Velho.", "publish_to_portal": true, "send_whatsapp": false, "revision": draft.revision + 1 }))
        .await
        .assert_status(409);
    let revision = CaseActExplanation::find_or_fail(draft.id).await?.revision;
    post_approve(&app, &fix, draft.id, "Texto para o novo cliente.", true, revision).await;

    let login = login_portal_client(&app, &fix).await?;
    assert_eq!(portal_explanations(&app, &login, fix.legal_case.id).await.len(), 1);
    assert!(export_for_contact(fix.firm.id, former).await?.is_empty());
    assert_eq!(export_for_contact(fix.firm.id, fix.contact.id).await?.len(), 1);
    Ok(())
}

/// How many explanations staff are told are not in the copy.
async fn left_out(firm_id: i64, contact_id: i64) -> laravel::Result<i64> {
    let counts = restricted_counts(firm_id, contact_id).await?;
    Ok(counts
        .iter()
        .find(|entry| entry.kind == "case_act_explanations")
        .map_or(0, |entry| entry.count))
}

/// The copy holds what the client reads in the portal, and nothing of a case in secrecy.
#[laravel::test(app = app_with_gemini)]
async fn the_lgpd_copy_has_the_explanations_the_client_can_read_now(app: Application) -> laravel::Result<()> {
    let mut fix = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let draft = seed_simple_draft(&fix).await?;
    post_approve(&app, &fix, draft.id, "Publicada.", true, draft.revision).await;
    let (firm_id, contact_id) = (fix.firm.id, fix.contact.id);
    let copied = async || export_for_contact(firm_id, contact_id).await.map(|rows| rows.len());
    assert!(PortalAccess::find_for_contact(firm_id, contact_id).await?.is_none());

    update!(fix.legal_case { confidentiality_level: "confidencial".to_owned() }).await?;
    assert_eq!(copied().await?, 1, "released and published");
    assert_eq!(left_out(firm_id, contact_id).await?, 0);
    update!(fix.legal_case { portal_enabled: false }).await?;
    assert_eq!(copied().await?, 0, "the client cannot read it now");
    assert_eq!(
        left_out(firm_id, contact_id).await?,
        1,
        "staff read that one is missing"
    );
    update!(fix.legal_case { portal_enabled: true }).await?;
    let mut row = CaseActExplanation::find_or_fail(draft.id).await?;
    update!(row { portal_visible: false }).await?;
    assert_eq!(copied().await?, 0, "never published");
    assert_eq!(left_out(firm_id, contact_id).await?, 1);
    update!(row { portal_visible: true }).await?;
    update!(fix.legal_case { confidentiality_level: "sigiloso".to_owned() }).await?;
    assert_eq!(copied().await?, 0);
    Ok(())
}
