use crate::common::encrypted::plain;
use app::mail::OutboxPlainMail;
use app::models::portal::PortalAuditLog;
use app::models::{Contact, Deadline, DocumentRequirement, LegalCase, Publication, User, VaultDocument};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::support::deadlines::{Calculation, CourtCalendar, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::mail;
use laravel::model::create;
use laravel::queue;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::civil;
use std::sync::Arc;

use super::{
    FakeLlmProvider, deliver_outbox, invite_contact, login_portal, minimal_pdf, multipart_body, setup_fixture,
};

fn fifteen_days_from_the_second_of_march() -> Calculation {
    let calendar = CourtCalendar::default();
    calendar
        .calculate(&DeadlineRequest {
            kind: DeadlineKind::Procedural,
            trigger_kind: TriggerKind::Publication,
            trigger_date: civil::date(2026, 3, 2),
            length: 15,
            unit: LengthUnit::BusinessDays,
            court: Default::default(),
            doubled_reason: None,
            substantive_nature: None,
            soft_offset_days: 2,
            alternate_trigger: None,
            recess: None,
        })
        .expect("calc")
}

/// Two deadlines on `case_id`: one visible on the portal and one internal. Returns the visible one.
async fn seed_deadlines(firm_id: i64, case_id: i64) -> laravel::Result<Deadline> {
    // Create deterministic deadline
    let calc = fifteen_days_from_the_second_of_march();

    let visible_deadline = create!(Deadline {
        firm_id: firm_id,
        legal_case_id: case_id,
        kind: "procedural".to_string(),
        title: "Contestação visível".to_string(),
        soft_deadline: calc.soft_date,
        fatal_deadline: calc.fatal_date,
        portal_visible: true,
    })
    .await?;
    create!(Deadline {
        firm_id: firm_id,
        legal_case_id: case_id,
        kind: "procedural".to_string(),
        title: "Prazo interno oculto".to_string(),
        soft_deadline: calc.soft_date,
        fatal_deadline: calc.fatal_date,
        portal_visible: false,
    })
    .await?;
    Ok(visible_deadline)
}

/// A publication whose summary was approved by `admin_id`, so the portal may show it.
async fn seed_approved_publication(firm_id: i64, case_id: i64, admin_id: i64) -> laravel::Result<()> {
    create!(Publication {
        firm_id: firm_id,
        source: "djen".to_string(),
        source_id: "pub-vis-1".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 3, 2),
        raw_text: "Texto técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "abc".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(case_id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_encrypted: Some("Audiência designada para 20/03.".to_string()),
        portal_summary_approved_by_id: Some(admin_id),
        portal_summary_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;
    Ok(())
}

/// An unapproved AI draft summary, which the portal must never show.
async fn seed_draft_publication(firm_id: i64, case_id: i64) -> laravel::Result<()> {
    create!(Publication {
        firm_id: firm_id,
        source: "djen".to_string(),
        source_id: "pub-draft-2".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 3, 3),
        raw_text: "Rascunho técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "def".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(case_id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_draft_encrypted: Some("Rascunho IA não aprovado".to_string()),
    })
    .await?;
    Ok(())
}

/// The case page shows the approved deadline and summary, and neither the internal deadline nor the draft.
async fn assert_portal_case_page(app: &Application, login_res: &TestResponse, case_id: i64, deadline: &Deadline) {
    let res = app
        .get(format!("/portal/processos/{case_id}"))
        .with_cookies_from(login_res)
        .await;
    res.assert_ok();
    let body = res.text();
    assert!(body.contains("Contestação visível"));
    assert!(!body.contains("Prazo interno oculto"));
    assert!(body.contains("Audiência designada"));
    assert!(!body.contains("Rascunho IA não aprovado"));
    assert!(body.contains(&deadline.fatal_deadline.to_string()));
}

/// Creates a requirement the client may be asked to satisfy on `case_id`.
async fn create_requirement(
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
    label: &str,
    expected_kind: &str,
) -> laravel::Result<DocumentRequirement> {
    create!(DocumentRequirement {
        firm_id: firm_id,
        legal_case_id: case_id,
        contact_id: contact_id,
        label_encrypted: label.to_string(),
        expected_kind: expected_kind.to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: false,
    })
    .await
}

/// Invites `contact` and turns the portal on for `case_id`.
pub(super) async fn enable_case_portal(app: &Application, admin: &User, contact: &Contact, case_id: i64) {
    invite_contact(app, admin, contact).await;
    app.put(format!("/erp/juridico/cases/{case_id}/portal"))
        .acting_as(admin)
        .form([("portal_enabled", "1")])
        .await
        .assert_redirect();
}

/// Asks the portal client to send the requirement `requirement_id`, with an instruction.
async fn request_document_in_portal(app: &Application, admin: &User, case_id: i64, requirement_id: i64) {
    app.put(format!(
        "/erp/juridico/processos/{case_id}/documentos-exigidos/{requirement_id}/portal"
    ))
    .acting_as(admin)
    .form([
        ("portal_requested", "1"),
        ("portal_instruction", "Envie conta de luz recente."),
    ])
    .await
    .assert_redirect();
}

/// Uploads a PDF against `requirement_id` through the portal.
async fn upload_requirement_file(app: &Application, login_res: &TestResponse, requirement_id: i64) -> TestResponse {
    let boundary = "----actazportalboundary";
    let body = multipart_body(boundary, "file", "doc.pdf", "application/pdf", &minimal_pdf());
    app.post(format!("/portal/solicitacoes/{requirement_id}/upload"))
        .with_cookies_from(login_res)
        .with_ip(PROXY)
        .header("x-forwarded-for", CLIENT_IP)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
}

/// Makes the AI document reader answer with a residence-proof reading for the next upload.
fn swap_residence_reader(app: &Application) {
    app.swap(RuntimeLlmOverride(Some(Arc::new(FakeLlmProvider::new(
        r#"{"detected_kind":"comprovante_residencia","legibility":"ok","detected_issue_date":"2026-03-01","detected_expiry_date":null,"holder_name_matches":"match","completeness":"complete","confidence":"high","issues":[],"summary":"RAW_AI_SECRET_SUMMARY"}"#,
    )))));
}

#[laravel::test]
async fn sealed_case_never_visible_and_curated_visibility_enforced(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact_a, mut case_a) = setup_fixture().await?;
    let mail = mail::fake();

    let visible_deadline = seed_deadlines(firm_a.id, case_a.id).await?;
    seed_approved_publication(firm_a.id, case_a.id, admin_a.id).await?;
    seed_draft_publication(firm_a.id, case_a.id).await?;

    invite_contact(&app, &admin_a, &contact_a).await;
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([
            ("portal_enabled", "1"),
            ("portal_status_summary", "Aguardando audiência."),
        ])
        .await
        .assert_redirect();

    let login_res = login_portal(&app, &mail, "ana@cliente.com.br").await;
    login_res.assert_redirect_to("/portal");
    assert_portal_case_page(&app, &login_res, case_a.id, &visible_deadline).await;

    // Sealing the case immediately disables portal visibility
    case_a.seal(admin_a.id).await?;
    let reloaded = LegalCase::find_or_fail(case_a.id).await?;
    assert!(!reloaded.portal_enabled);
    app.get(format!("/portal/processos/{}", case_a.id))
        .with_cookies_from(&login_res)
        .await
        .assert_status(404);

    // Cannot re-enable portal while sealed
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([("portal_enabled", "1")])
        .await
        .assert_invalid(&["portal_enabled"]);

    Ok(())
}

/// The upload created a vault document for the requirement, filed under `firm_id`.
async fn assert_vault_document_created(firm_id: i64, requirement_id: i64) -> laravel::Result<()> {
    let requirement = DocumentRequirement::find_or_fail(requirement_id).await?;
    let vault_id = requirement.vault_document_id.expect("vault doc created");
    let vault_doc = VaultDocument::find_or_fail(vault_id).await?;
    assert_eq!(vault_doc.firm_id, firm_id);
    assert_upload_has_the_client_address(firm_id).await
}

/// The portal page never leaks the raw AI summary of an upload.
async fn assert_portal_page_hides_ai_summary(app: &Application, login_res: &TestResponse, case_id: i64) {
    let case_page = app
        .get(format!("/portal/processos/{case_id}"))
        .with_cookies_from(login_res)
        .await;
    case_page.assert_ok();
    assert!(!case_page.text().contains("RAW_AI_SECRET_SUMMARY"));
}

/// Delivers the outbox and asserts that the document request e-mail omits the label plaintext.
async fn assert_neutral_document_request_mail(mail: &mail::MailFake, forbidden_label: &str) -> laravel::Result<()> {
    deliver_outbox().await?;
    mail.assert_sent::<OutboxPlainMail>();
    let sent = mail.sent::<OutboxPlainMail>();
    assert!(
        sent.iter()
            .any(|mail| mail.mailable().subject.starts_with("Solicitação de documento"))
    );
    assert!(
        sent.iter().all(|mail| !mail.mailable().body.contains(forbidden_label)),
        "document label must never appear in plaintext e-mail"
    );
    Ok(())
}

/// The address of the proxy in front of the app, and of the client behind it (#486).
const PROXY: [u8; 4] = [10, 0, 0, 2];
const CLIENT_IP: &str = "203.0.113.5";

fn behind_a_proxy() -> Application {
    app::testing::configure()
        .with_env("TRUSTED_PROXIES", "10.0.0.2")
        .create()
}

/// The upload is recorded with the address of the client, not of the proxy.
async fn assert_upload_has_the_client_address(firm_id: i64) -> laravel::Result<()> {
    let audit = PortalAuditLog::query()
        .filter(PortalAuditLog::firm_id.eq(firm_id) & PortalAuditLog::action.eq("portal.document.uploaded"))
        .first_or_fail()
        .await?;
    assert_eq!(plain(&audit.ip_address_encrypted).map(String::as_str), Some(CLIENT_IP));
    Ok(())
}

#[laravel::test(app = behind_a_proxy)]
async fn document_request_upload_and_validation(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact_a, case_a) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    let _queue = queue::fake();

    let req_open = create_requirement(
        firm_a.id,
        case_a.id,
        contact_a.id,
        "Comprovante de residência",
        "comprovante_residencia",
    )
    .await?;
    let req_unrequested = create_requirement(firm_a.id, case_a.id, contact_a.id, "Documento interno", "outro").await?;
    enable_case_portal(&app, &admin_a, &contact_a, case_a.id).await;

    // Mark req_open as requested in portal -> enqueues neutral email notification in outbox
    request_document_in_portal(&app, &admin_a, case_a.id, req_open.id).await;
    assert_neutral_document_request_mail(&mail, "Comprovante de residência").await?;

    // Log in client
    let login_res = login_portal(&app, &mail, "ana@cliente.com.br").await;
    login_res.assert_redirect_to("/portal");

    // Upload against unrequested requirement -> 404
    upload_requirement_file(&app, &login_res, req_unrequested.id)
        .await
        .assert_status(404);

    // Upload against open requested requirement -> Vault + validation
    swap_residence_reader(&app);
    upload_requirement_file(&app, &login_res, req_open.id)
        .await
        .assert_redirect();

    assert_vault_document_created(firm_a.id, req_open.id).await?;
    assert_portal_page_hides_ai_summary(&app, &login_res, case_a.id).await;

    Ok(())
}
