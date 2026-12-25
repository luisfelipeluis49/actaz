//! A publication that is moved to another case takes nothing along that was written for the former client (#519).

use app::models::case_act_explanation::CaseActExplanation;
use app::models::{Contact, DocumentRequirement, LegalCase, Publication};
use app::services::agent_runtime::load_portal_visible_cases_for_contact;
use laravel::db;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::{TestResponse, prelude::*};

use super::workflow::{portal_explanations, post_approve, seed_simple_draft};
use super::{CaseFixture, app_with_gemini, login_portal_client, seed_open_case_with_publication};

const FOR_ANA: &str = "Texto escrito para a primeira cliente.";
const FOR_BRUNO: &str = "Texto escrito para o segundo cliente.";

/// The same firm and publication, seen from the released case of a second client.
async fn second_case(fix: &CaseFixture) -> laravel::Result<CaseFixture> {
    let contact = create!(Contact::factory() {
        firm_id: fix.firm.id,
        name: "Bruno Segundo Cliente",
        email: Some("bruno.segundo@example.test".to_string()),
    })
    .await?;
    let legal_case = create!(LegalCase::factory() {
        firm_id: fix.firm.id,
        contact_id: Some(contact.id),
        responsible_user_id: Some(fix.admin.id),
        title: "Outra ação",
        portal_enabled: true,
    })
    .await?;
    Ok(CaseFixture {
        firm: fix.firm.clone(),
        admin: fix.admin.clone(),
        contact,
        legal_case,
        publication: fix.publication.clone(),
    })
}

async fn link_to(app: &Application, fix: &CaseFixture) {
    app.post(format!("/erp/juridico/publicacoes/{}/processo", fix.publication.id))
        .acting_as(&fix.admin)
        .form([("legal_case_id", fix.legal_case.id.to_string())])
        .await
        .assert_redirect();
}

async fn approve(app: &Application, fix: &CaseFixture, explanation_id: i64, revision: i64) -> TestResponse {
    app.post(format!(
        "/erp/juridico/cases/{}/explicacoes/{explanation_id}/aprovar",
        fix.legal_case.id
    ))
    .acting_as(&fix.admin)
    .json(json!({ "approved_text": FOR_ANA, "publish_to_portal": true, "send_whatsapp": false, "revision": revision }))
    .await
}

async fn save_summary(app: &Application, fix: &CaseFixture, visible: bool) -> TestResponse {
    app.put(format!(
        "/erp/juridico/cases/{}/publicacoes/{}/portal",
        fix.legal_case.id, fix.publication.id
    ))
    .acting_as(&fix.admin)
    .json(json!({ "portal_visible": visible, "portal_summary": FOR_ANA }))
    .await
}

async fn assert_nothing_released(publication_id: i64) -> laravel::Result<()> {
    let row = Publication::find_or_fail(publication_id).await?;
    assert!(!row.portal_visible);
    assert!(row.portal_summary_encrypted.is_none() && row.portal_summary_draft_encrypted.is_none());
    assert!(row.portal_summary_approved_by_id.is_none() && row.portal_summary_approved_at.is_none());
    Ok(())
}

/// What the assistant may tell the client about the publications of the case.
async fn told_by_the_assistant(fix: &CaseFixture) -> laravel::Result<usize> {
    let cases = load_portal_visible_cases_for_contact(fix.firm.id, fix.contact.id).await?;
    Ok(cases.iter().map(|case| case.movements.len()).sum())
}

#[laravel::test(app = app_with_gemini)]
async fn the_client_of_the_new_case_reads_nothing_of_the_former_one(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let ana = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let bruno = second_case(&ana).await?;
    let draft = seed_simple_draft(&ana).await?;
    let ana_login = login_portal_client(&app, &ana).await?;
    let bruno_login = login_portal_client(&app, &bruno).await?;
    post_approve(&app, &ana, draft.id, FOR_ANA, true, draft.revision).await;
    assert_eq!(told_by_the_assistant(&ana).await?, 1);
    let approved = CaseActExplanation::find_or_fail(draft.id).await?;

    link_to(&app, &bruno).await;

    assert_nothing_released(ana.publication.id).await?;
    let hidden = CaseActExplanation::find_or_fail(draft.id).await?;
    assert!(!hidden.portal_visible);
    assert_eq!(hidden.revision, approved.revision + 1);
    for (fix, login) in [(&ana, &ana_login), (&bruno, &bruno_login)] {
        assert!(portal_explanations(&app, login, fix.legal_case.id).await.is_empty());
        let page = app
            .get(format!("/portal/processos/{}", fix.legal_case.id))
            .with_cookies_from(login)
            .await;
        assert!(!page.text().contains(FOR_ANA));
        assert_eq!(told_by_the_assistant(fix).await?, 0);
    }
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn an_explanation_is_written_again_for_the_client_of_the_new_case(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let ana = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let bruno = second_case(&ana).await?;
    let draft = seed_simple_draft(&ana).await?;
    link_to(&app, &bruno).await;

    // Neither the form that was open nor a new one publishes it in the case it has left.
    let revision = CaseActExplanation::find_or_fail(draft.id).await?.revision;
    for seen in [draft.revision, revision] {
        approve(&app, &ana, draft.id, seen).await.assert_status(409);
    }
    assert!(!CaseActExplanation::find_or_fail(draft.id).await?.portal_visible);

    let again = seed_simple_draft(&bruno).await?;
    assert_eq!(again.legal_case_id, bruno.legal_case.id);
    approve(&app, &ana, again.id, again.revision).await.assert_status(404);
    post_approve(&app, &bruno, again.id, FOR_BRUNO, true, again.revision).await;
    let login = login_portal_client(&app, &bruno).await?;
    assert_eq!(portal_explanations(&app, &login, bruno.legal_case.id).await.len(), 1);
    assert_eq!(told_by_the_assistant(&bruno).await?, 1);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn a_saved_summary_stays_with_its_case_and_goes_with_a_move(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let ana = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let bruno = second_case(&ana).await?;
    save_summary(&app, &ana, true).await.assert_redirect();
    link_to(&app, &ana).await;
    let kept = Publication::find_or_fail(ana.publication.id).await?;
    assert!(kept.portal_visible && kept.portal_summary_encrypted.is_some());

    // Saved but not shown: it would wait in the form of the other client's case.
    save_summary(&app, &ana, false).await.assert_redirect();
    link_to(&app, &bruno).await;
    assert_nothing_released(ana.publication.id).await?;
    save_summary(&app, &ana, true).await.assert_status(404);
    assert_nothing_released(ana.publication.id).await
}

#[laravel::test(app = app_with_gemini)]
async fn a_publication_of_a_deleted_case_starts_anew(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let ana = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let bruno = second_case(&ana).await?;
    save_summary(&app, &ana, true).await.assert_redirect();
    db::query!("DELETE FROM legal_cases WHERE id = {ana.legal_case.id}")
        .delete()
        .await?;
    let left = Publication::find_or_fail(ana.publication.id).await?;
    assert!(left.legal_case_id.is_none() && left.portal_visible);

    link_to(&app, &bruno).await;
    assert_nothing_released(ana.publication.id).await
}

/// A new client of the case, or a new person for the document, does not find texts that were saved but not shown.
#[laravel::test(app = app_with_gemini)]
async fn unshown_texts_do_not_wait_for_the_next_client(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let ana = seed_open_case_with_publication("Despacho de 20/12/2026.").await?;
    let bruno = second_case(&ana).await?;
    save_summary(&app, &ana, false).await.assert_redirect();
    let mut requirement = create!(DocumentRequirement {
        firm_id: ana.firm.id,
        legal_case_id: ana.legal_case.id,
        contact_id: ana.contact.id,
        label_encrypted: "RG".to_string(),
        expected_kind: "rg_cnh".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_instruction_encrypted: Some(FOR_ANA.to_string()),
        portal_client_message_encrypted: Some(FOR_ANA.to_string()),
    })
    .await?;
    let base = format!("/erp/juridico/processos/{}/documentos-exigidos", ana.legal_case.id);
    app.put(format!("{base}/{}", requirement.id))
        .acting_as(&ana.admin)
        .json(json!({ "label": "RG", "expected_kind": "rg_cnh", "contact_id": bruno.contact.id }))
        .await
        .assert_redirect();
    assert_no_texts(requirement.id).await?;

    update!(requirement {
        portal_instruction_encrypted: Some(FOR_ANA.to_string())
    })
    .await?;
    app.put(format!("/erp/juridico/cases/{}", ana.legal_case.id))
        .acting_as(&ana.admin)
        .json(json!({ "case_type": "judicial", "status": "active", "title": "Ação", "contact_id": bruno.contact.id }))
        .await
        .assert_redirect();
    assert_no_texts(requirement.id).await?;
    assert_nothing_released(ana.publication.id).await
}

async fn assert_no_texts(requirement_id: i64) -> laravel::Result<()> {
    let row = DocumentRequirement::find_or_fail(requirement_id).await?;
    assert!(row.portal_instruction_encrypted.is_none() && row.portal_client_message_encrypted.is_none());
    Ok(())
}
