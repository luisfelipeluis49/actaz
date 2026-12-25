use super::{ScriptedProvider, app_with_gemini, seed_requirement, setup_fixture, store_case_pdf};
use app::models::{
    Contact, DocumentRequirement, DocumentValidationResult, FirmUser, LegalCase, Profile, User, VaultDocument,
};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{AgentCompletion, LlmError};
use app::services::document_validation;
use app::services::{crm_retention, member_removal, retention};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use laravel::{crypt, db};
use std::sync::Arc;

#[laravel::test(app = app_with_gemini)]
async fn scrubs_on_sealing_erasure_contact_erasure_and_member_removal(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collaborator, _firm_b, _admin_b, mut contact, mut legal_case) = setup_fixture(true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider)));

    let departing_admin = seed_departing_admin(firm_a.id).await?;
    let mut req =
        seed_reviewed_requirement(firm_a.id, legal_case.id, contact.id, admin_a.id, departing_admin.id).await?;
    let doc = store_case_pdf(firm_a.id, legal_case.id, contact.id, admin_a.id, "Doc").await?;
    document_validation::validate(&departing_admin, &mut req, &doc).await?;

    // 1. Member removal scrubs the departed member's review notes, but preserves
    // validation findings (`document_validation_results`) because they belong to the case document.
    assert_member_removal_keeps_findings(firm_a.id, &departing_admin, req.id).await?;

    // 2. Case sealing scrubs labels and validation findings
    seal_case_scrubs_labels(&mut legal_case, req.id).await?;

    // 3. Key rotation runs cleanly
    app.command("sealed:rotate-keys").await.assert_successful();

    // 4. Case erasure scrubs results & requirements
    erase_case_scrubs_requirements(&mut legal_case, req.id).await?;

    // 5. Contact erasure (lead) deletes linked requirements and validation results
    erase_lead_contact(firm_a.id, legal_case.id, admin_a.id, doc.id).await?;

    // 6. Client contact erasure/anonymization scrubs requirements & results while keeping row
    anonymize_client_contact(&mut contact).await?;
    let client_req = seed_client_requirement(firm_a.id, legal_case.id, contact.id, admin_a.id, doc.id).await?;
    let client_res_id = seed_client_result(firm_a.id, client_req.id, admin_a.id, doc.id).await?;
    assert_client_sweep_scrubs(firm_a.id, client_req.id, client_res_id).await?;

    Ok(())
}

/// Adds a second administrator to the firm, who is removed in step 1.
async fn seed_departing_admin(firm_id: i64) -> laravel::Result<User> {
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let departing_admin = create!(User::factory() {
        name: "Admin Removido".to_string(),
        email: "admin-removido-docval@example.com".to_string(),
    })
    .await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: departing_admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    Ok(departing_admin)
}

/// A requirement whose review notes were written by `reviewer_id`.
async fn seed_reviewed_requirement(
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
    admin_id: i64,
    reviewer_id: i64,
) -> laravel::Result<DocumentRequirement> {
    create!(DocumentRequirement {
        firm_id: firm_id,
        legal_case_id: case_id,
        contact_id: contact_id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("Exigência sensível")?,
        expected_kind: "comprovante_residencia".to_string(),
        max_age_days: Some(90),
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: Some(reviewer_id),
        reviewed_at: Some(laravel::now()),
        review_notes_encrypted: Some(crypt::encrypt_string("Nota do colaborador")?),
        created_by_id: Some(admin_id),
    })
    .await
}

/// Removing the member scrubs their review notes but keeps the validation findings.
async fn assert_member_removal_keeps_findings(firm_id: i64, departed: &User, req_id: i64) -> laravel::Result<()> {
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_id) & FirmUser::user_id.eq(departed.id))
        .first()
        .await?
        .expect("membership");
    member_removal::remove(membership.user_id, &membership, &Default::default()).await?;
    let after_member = DocumentRequirement::find_or_fail(req_id).await?;
    assert_eq!(
        after_member.review_notes_encrypted.as_ref().unwrap().as_str(),
        "[removido]"
    );
    let after_member_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req_id))
        .first()
        .await?
        .expect("result");
    assert_ne!(
        after_member_res.summary_encrypted.as_ref().unwrap().as_str(),
        "[removido]"
    );
    assert_eq!(after_member_res.requested_by_id, Some(departed.id));
    Ok(())
}

/// Sealing the case scrubs requirement labels and validation summaries.
async fn seal_case_scrubs_labels(legal_case: &mut LegalCase, req_id: i64) -> laravel::Result<()> {
    let text = legal_case.text();
    legal_case.write_text(text, true).await?;
    let after_seal = DocumentRequirement::find_or_fail(req_id).await?;
    assert_eq!(after_seal.label_encrypted.as_str(), "[sigiloso]");
    let seal_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req_id))
        .first()
        .await?
        .expect("result");
    assert_eq!(seal_res.summary_encrypted.as_ref().unwrap().as_str(), "[sigiloso]");
    assert!(seal_res.detected_issue_date.is_none());
    Ok(())
}

/// Purging a closed case scrubs its requirements.
async fn erase_case_scrubs_requirements(legal_case: &mut LegalCase, req_id: i64) -> laravel::Result<()> {
    let past_closed: civil::Date = "2020-01-01".parse().unwrap();
    laravel::model::update!(legal_case {
        status: "closed".to_string(),
        closed_on: Some(past_closed),
    })
    .await?;
    let today: civil::Date = "2026-12-06".parse().unwrap();
    retention::purge_case(today, legal_case).await?;
    let after_erase = DocumentRequirement::find_or_fail(req_id).await?;
    assert_eq!(after_erase.label_encrypted.as_str(), "[eliminado]");
    Ok(())
}

/// Erasing a lead deletes its requirement and validation results.
async fn erase_lead_contact(firm_id: i64, case_id: i64, admin_id: i64, doc_id: i64) -> laravel::Result<()> {
    let lead = create!(Contact::factory() {
        firm_id: firm_id,
        contact_type: "lead",
        name: "Lead Apagado",
    })
    .await?;
    let lead_req = seed_lead_requirement(firm_id, case_id, lead.id, admin_id, doc_id).await?;
    seed_lead_result(firm_id, lead_req.id, admin_id, doc_id).await?;
    assert!(crm_retention::request_erasure(firm_id, lead.id, admin_id).await?);
    assert!(
        DocumentRequirement::find(lead_req.id).await?.is_none(),
        "lead requirement must be deleted on lead erasure"
    );
    assert!(
        DocumentValidationResult::query()
            .filter(DocumentValidationResult::requirement_id.eq(lead_req.id))
            .first()
            .await?
            .is_none(),
        "lead validation result must be deleted on lead erasure"
    );
    Ok(())
}

async fn seed_lead_requirement(
    firm_id: i64,
    case_id: i64,
    lead_id: i64,
    admin_id: i64,
    doc_id: i64,
) -> laravel::Result<DocumentRequirement> {
    create!(DocumentRequirement {
        firm_id: firm_id,
        legal_case_id: case_id,
        contact_id: lead_id,
        vault_document_id: Some(doc_id),
        label_encrypted: crypt::encrypt_string("RG do lead")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "recebido".to_string(),
        manual_validation: true,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_id),
    })
    .await
}

async fn seed_lead_result(firm_id: i64, req_id: i64, admin_id: i64, doc_id: i64) -> laravel::Result<()> {
    create!(DocumentValidationResult {
        firm_id: firm_id,
        requirement_id: req_id,
        vault_document_id: doc_id,
        requested_by_id: Some(admin_id),
        outcome: "manual".to_string(),
        detected_kind: "indeterminado".to_string(),
        kind_matches: None::<bool>,
        legibility: "indeterminado".to_string(),
        detected_issue_date: None::<civil::Date>,
        detected_expiry_date: None::<civil::Date>,
        age_days: None::<i32>,
        within_max_age: None::<bool>,
        holder_name_matches: "indeterminado".to_string(),
        completeness: "indeterminado".to_string(),
        confidence: "indeterminado".to_string(),
        issues_json_encrypted: crypt::encrypt_string("[\"Lead\"]")?,
        summary_encrypted: Some(crypt::encrypt_string("Resumo do lead")?),
        provider: None::<String>,
        model: None::<String>,
        finish_reason: None::<String>,
        input_tokens: None::<i64>,
        output_tokens: None::<i64>,
        thought_tokens: None::<i64>,
        total_tokens: None::<i64>,
        request_id: None::<String>,
    })
    .await?;
    Ok(())
}

/// Client contacts keep their row; the contact type becomes client and the mandate has ended.
async fn anonymize_client_contact(contact: &mut Contact) -> laravel::Result<()> {
    laravel::model::update!(contact {
        contact_type: "client".to_string(),
    })
    .await?;
    let contact_id = contact.id;
    db::query!("UPDATE contacts SET contract_mandate_ended_on = '2020-01-01' WHERE id = {contact_id}")
        .update()
        .await?;
    Ok(())
}

async fn seed_client_requirement(
    firm_id: i64,
    case_id: i64,
    client_id: i64,
    admin_id: i64,
    doc_id: i64,
) -> laravel::Result<DocumentRequirement> {
    create!(DocumentRequirement {
        firm_id: firm_id,
        legal_case_id: case_id,
        contact_id: client_id,
        vault_document_id: Some(doc_id),
        label_encrypted: crypt::encrypt_string("RG do cliente")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "recebido".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: Some(crypt::encrypt_string("Nota do cliente")?),
        created_by_id: Some(admin_id),
    })
    .await
}

/// Stores a completed validation for the client's requirement; returns the result id.
async fn seed_client_result(firm_id: i64, req_id: i64, admin_id: i64, doc_id: i64) -> laravel::Result<i64> {
    let client_res = create!(DocumentValidationResult {
        firm_id: firm_id,
        requirement_id: req_id,
        vault_document_id: doc_id,
        requested_by_id: Some(admin_id),
        outcome: "ok".to_string(),
        detected_kind: "rg_cnh".to_string(),
        kind_matches: Some(true),
        legibility: "ok".to_string(),
        detected_issue_date: Some("2026-01-10".parse::<civil::Date>().unwrap()),
        detected_expiry_date: None::<civil::Date>,
        age_days: Some(330),
        within_max_age: None::<bool>,
        holder_name_matches: "match".to_string(),
        completeness: "complete".to_string(),
        confidence: "high".to_string(),
        issues_json_encrypted: crypt::encrypt_string("[\"Dado pessoal\"]")?,
        summary_encrypted: Some(crypt::encrypt_string("Resumo pessoal")?),
        provider: Some("fake".to_string()),
        model: Some("fake-fast-v1".to_string()),
        finish_reason: Some("completed".to_string()),
        input_tokens: Some(10),
        output_tokens: Some(10),
        thought_tokens: None::<i64>,
        total_tokens: Some(20),
        request_id: Some("req-client".to_string()),
    })
    .await?;
    Ok(client_res.id)
}

/// A far-future sweep scrubs the client's requirement and result, keeping both rows.
async fn assert_client_sweep_scrubs(firm_id: i64, req_id: i64, res_id: i64) -> laravel::Result<()> {
    let future_sweep: civil::Date = "2035-01-01".parse().unwrap();
    assert!(crm_retention::sweep_firm(firm_id, future_sweep).await? >= 1);
    let scrubbed_client_req = DocumentRequirement::find_or_fail(req_id).await?;
    assert_eq!(scrubbed_client_req.label_encrypted.as_str(), "[eliminado]");
    assert_eq!(
        scrubbed_client_req.review_notes_encrypted.as_ref().unwrap().as_str(),
        "[eliminado]"
    );
    let scrubbed_client_res = DocumentValidationResult::find_or_fail(res_id).await?;
    assert_eq!(
        scrubbed_client_res.summary_encrypted.as_ref().unwrap().as_str(),
        "[eliminado]"
    );
    assert!(scrubbed_client_res.detected_issue_date.is_none());
    Ok(())
}

fn oversized_completion() -> AgentCompletion {
    AgentCompletion {
        content: "x".repeat(document_validation::MAX_MODEL_OUTPUT_BYTES + 100),
        provider: "fake".to_string(),
        model: "fake-fast-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: None,
        request_id: Some("req-oversized".to_string()),
        continuation: None,
    }
}

/// Oversized model output (> 16 KiB) is rejected as an error before parsing; returns the refreshed requirement.
async fn oversized_output_is_error(
    app: &Application,
    admin: &User,
    doc: &VaultDocument,
    mut req: DocumentRequirement,
) -> laravel::Result<DocumentRequirement> {
    let oversized_provider = Arc::new(ScriptedProvider::new([Ok(oversized_completion())]));
    app.swap(RuntimeLlmOverride(Some(oversized_provider)));
    document_validation::validate(admin, &mut req, doc).await?;
    let after_oversized = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_oversized.status, "requer_atencao");
    let latest_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req.id))
        .order_by(DocumentValidationResult::id.desc())
        .first()
        .await?
        .expect("oversized error result");
    assert_eq!(latest_res.outcome, "error");
    Ok(after_oversized)
}

/// Attach A, attach B, finish A's late job: the requirement still points to B. Returns the B row.
async fn stale_job_keeps_newer_attachment(
    admin: &User,
    mut req_for_a: DocumentRequirement,
    doc_a: &VaultDocument,
    doc_b: &VaultDocument,
) -> laravel::Result<DocumentRequirement> {
    laravel::model::update!(req_for_a {
        vault_document_id: Some(doc_a.id),
        status: "em_validacao".to_string(),
    })
    .await?;
    let mut req_b = DocumentRequirement::find_or_fail(req_for_a.id).await?;
    laravel::model::update!(req_b {
        vault_document_id: Some(doc_b.id),
        status: "recebido".to_string(),
    })
    .await?;
    let ok_provider = ScriptedProvider::default();
    let today: civil::Date = "2026-12-06".parse().unwrap();
    document_validation::execute_validation(&ok_provider, Some(admin), &mut req_for_a, doc_a, today).await?;
    let still_b = DocumentRequirement::find_or_fail(req_b.id).await?;
    assert_eq!(still_b.vault_document_id, Some(doc_b.id));
    assert_eq!(still_b.status, "recebido");
    Ok(still_b)
}

/// A staff `validado` decision is not overwritten by a late job. Returns the decided row.
async fn decided_status_is_not_overwritten(
    admin: &User,
    mut req_decided: DocumentRequirement,
    doc_b: &VaultDocument,
) -> laravel::Result<DocumentRequirement> {
    laravel::model::update!(req_decided {
        status: "validado".to_string(),
        reviewed_by_id: Some(admin.id),
        reviewed_at: Some(laravel::now()),
    })
    .await?;
    let ok_provider = ScriptedProvider::default();
    let today: civil::Date = "2026-12-06".parse().unwrap();
    let mut stale_snapshot = req_decided.clone();
    stale_snapshot.status = "em_validacao".to_string();
    stale_snapshot.vault_document_id = Some(doc_b.id);
    document_validation::execute_validation(&ok_provider, Some(admin), &mut stale_snapshot, doc_b, today).await?;
    let still_validado = DocumentRequirement::find_or_fail(req_decided.id).await?;
    assert_eq!(still_validado.status, "validado");
    Ok(still_validado)
}

/// A soft-deleted document at job time marks `requer_atencao`, never stuck in `em_validacao`.
async fn soft_deleted_document_marks_attention(
    admin: &User,
    mut req_del: DocumentRequirement,
    doc_a: &VaultDocument,
) -> laravel::Result<()> {
    laravel::model::update!(req_del {
        vault_document_id: Some(doc_a.id),
        status: "em_validacao".to_string(),
    })
    .await?;
    let ok_provider = ScriptedProvider::default();
    let today: civil::Date = "2026-12-06".parse().unwrap();
    let mut doc_a_mut = VaultDocument::find_or_fail(doc_a.id).await?;
    laravel::model::update!(doc_a_mut {
        deleted_at: Some(laravel::now()),
    })
    .await?;
    document_validation::execute_validation(&ok_provider, Some(admin), &mut req_del, &doc_a_mut, today).await?;
    let after_del = DocumentRequirement::find_or_fail(req_del.id).await?;
    assert_eq!(after_del.status, "requer_atencao");
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn never_stuck_in_em_validacao_stale_job_guard_and_bounded_output(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(true).await?;

    let mut req = seed_requirement(firm_a.id, legal_case.id, contact.id, admin_a.id, "CNH", "rg_cnh", None).await?;
    let doc_a = store_case_pdf(firm_a.id, legal_case.id, contact.id, admin_a.id, "Doc A").await?;
    let doc_b = store_case_pdf(firm_a.id, legal_case.id, contact.id, admin_a.id, "Doc B").await?;

    // 1. Provider error never leaves requirement stuck in `em_validacao`
    let failing_provider = Arc::new(ScriptedProvider::new([Err(LlmError::Timeout)]));
    app.swap(RuntimeLlmOverride(Some(failing_provider.clone())));
    document_validation::validate(&admin_a, &mut req, &doc_a).await?;
    let after_err = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_err.status, "requer_atencao");

    // 2. Oversized model output (> 16 KiB) is rejected as error before parsing
    let after_oversized = oversized_output_is_error(&app, &admin_a, &doc_a, after_err).await?;

    // 3. Stale-job guard: attach A -> attach B -> finish A's late job -> requirement still points to B
    let still_b = stale_job_keeps_newer_attachment(&admin_a, after_oversized, &doc_a, &doc_b).await?;

    // 4. Staff `validado` decision is not overwritten by a late job
    let still_validado = decided_status_is_not_overwritten(&admin_a, still_b, &doc_b).await?;

    // 5. Soft-deleted VaultDocument at job time marks `requer_atencao` (never stuck in `em_validacao`)
    soft_deleted_document_marks_attention(&admin_a, still_validado, &doc_a).await?;

    Ok(())
}
