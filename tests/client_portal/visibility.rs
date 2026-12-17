use app::mail::{PortalDocumentRequestMail, PortalLoginCodeMail};
use app::models::{Deadline, DocumentRequirement, LegalCase, Publication, VaultDocument};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::support::deadlines::{CourtCalendar, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::crypt;
use laravel::mail;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::civil;
use std::sync::Arc;

use super::{FakeLlmProvider, minimal_pdf, multipart_body, setup_fixture};

#[laravel::test]
async fn sealed_case_never_visible_and_curated_visibility_enforced(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact_a, mut case_a) = setup_fixture().await?;
    let mail = mail::fake();

    // Create deterministic deadline
    let calendar = CourtCalendar::default();
    let calc = calendar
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
        })
        .expect("calc");

    let visible_deadline = create!(Deadline {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        kind: "procedural".to_string(),
        title: "Contestação visível".to_string(),
        soft_deadline: calc.soft_date,
        fatal_deadline: calc.fatal_date,
        portal_visible: true,
    })
    .await?;
    let _hidden_deadline = create!(Deadline {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        kind: "procedural".to_string(),
        title: "Prazo interno oculto".to_string(),
        soft_deadline: calc.soft_date,
        fatal_deadline: calc.fatal_date,
        portal_visible: false,
    })
    .await?;

    // Publication: one approved & visible, one unapproved AI draft
    let _visible_pub = create!(Publication {
        firm_id: firm_a.id,
        source: "djen".to_string(),
        source_id: "pub-vis-1".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 3, 2),
        raw_text: "Texto técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "abc".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(case_a.id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_encrypted: Some("Audiência designada para 20/03.".to_string()),
        portal_summary_approved_by_id: Some(admin_a.id),
        portal_summary_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let _unapproved_pub = create!(Publication {
        firm_id: firm_a.id,
        source: "djen".to_string(),
        source_id: "pub-draft-2".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 3, 3),
        raw_text: "Rascunho técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "def".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(case_a.id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_draft_encrypted: Some("Rascunho IA não aprovado".to_string()),
    })
    .await?;

    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_a.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([
            ("portal_enabled", "1"),
            ("portal_status_summary", "Aguardando audiência."),
        ])
        .await
        .assert_redirect();

    app.post("/portal/entrar").form([("email", "ana@cliente.com.br")]).await;
    let otp = mail.sent::<PortalLoginCodeMail>()[0].mailable().otp_code.clone();
    let login_res = app
        .post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp.as_str())])
        .await;
    login_res.assert_redirect_to("/portal");

    let res = app
        .get(format!("/portal/processos/{}", case_a.id))
        .with_cookies_from(&login_res)
        .await;
    res.assert_ok();
    let body = res.text();
    assert!(body.contains("Contestação visível"));
    assert!(!body.contains("Prazo interno oculto"));
    assert!(body.contains("Audiência designada"));
    assert!(!body.contains("Rascunho IA não aprovado"));
    assert!(body.contains(&visible_deadline.fatal_deadline.to_string()));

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

#[laravel::test]
async fn document_request_upload_and_validation(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact_a, case_a) = Box::pin(setup_fixture()).await?;
    let mail = mail::fake();
    let _queue = queue::fake();

    let mut req_open = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        contact_id: contact_a.id,
        label_encrypted: crypt::encrypt_string("Comprovante de residência")?,
        expected_kind: "comprovante_residencia".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: false,
    })
    .await?;

    let req_unrequested = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        contact_id: contact_a.id,
        label_encrypted: crypt::encrypt_string("Documento interno")?,
        expected_kind: "outro".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: false,
    })
    .await?;

    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_a.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([("portal_enabled", "1")])
        .await
        .assert_redirect();

    // Mark req_open as requested in portal -> sends email notification
    app.put(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}/portal",
        case_a.id, req_open.id
    ))
    .acting_as(&admin_a)
    .form([
        ("portal_requested", "1"),
        ("portal_instruction", "Envie conta de luz recente."),
    ])
    .await
    .assert_redirect();
    mail.assert_sent::<PortalDocumentRequestMail>();

    // Log in client
    app.post("/portal/entrar").form([("email", "ana@cliente.com.br")]).await;
    let otp = mail.sent::<PortalLoginCodeMail>()[0].mailable().otp_code.clone();
    let login_res = app
        .post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp.as_str())])
        .await;
    login_res.assert_redirect_to("/portal");

    // Upload against unrequested requirement -> 404
    let boundary = "----actazportalboundary";
    let body = multipart_body(boundary, "file", "doc.pdf", "application/pdf", &minimal_pdf());
    app.post(format!("/portal/solicitacoes/{}/upload", req_unrequested.id))
        .with_cookies_from(&login_res)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body.clone())
        .await
        .assert_status(404);

    // Upload against open requested requirement -> Vault + validation
    app.swap(RuntimeLlmOverride(Some(Arc::new(FakeLlmProvider::new(
        r#"{"detected_kind":"comprovante_residencia","legibility":"ok","detected_issue_date":"2026-03-01","detected_expiry_date":null,"holder_name_matches":"match","completeness":"complete","confidence":"high","issues":[],"summary":"RAW_AI_SECRET_SUMMARY"}"#,
    )))));
    app.post(format!("/portal/solicitacoes/{}/upload", req_open.id))
        .with_cookies_from(&login_res)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
        .assert_redirect();

    req_open = DocumentRequirement::find_or_fail(req_open.id).await?;
    let vault_id = req_open.vault_document_id.expect("vault doc created");
    let vault_doc = VaultDocument::find_or_fail(vault_id).await?;
    assert_eq!(vault_doc.firm_id, firm_a.id);

    // Portal page never leaks raw AI summary
    let case_page = app
        .get(format!("/portal/processos/{}", case_a.id))
        .with_cookies_from(&login_res)
        .await;
    case_page.assert_ok();
    assert!(!case_page.text().contains("RAW_AI_SECRET_SUMMARY"));

    Ok(())
}
