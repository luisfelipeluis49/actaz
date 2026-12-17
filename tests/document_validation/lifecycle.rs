use super::{ScriptedProvider, app_with_gemini, minimal_pdf, setup_fixture};
use app::models::{Contact, DocumentRequirement, DocumentValidationResult, FirmUser, Profile, User, VaultDocument};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{AgentCompletion, LlmError};
use app::services::document_validation;
use app::services::vault::{NewDocument, store_bytes};
use app::services::{crm_retention, member_removal, retention};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use laravel::{crypt, db};
use std::sync::Arc;

#[laravel::test(app = app_with_gemini)]
async fn scrubs_on_sealing_erasure_contact_erasure_and_member_removal(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collaborator, _firm_b, _admin_b, contact, mut legal_case) = setup_fixture(true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider)));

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
        firm_id: firm_a.id,
        user_id: departing_admin.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("Exigência sensível")?,
        expected_kind: "comprovante_residencia".to_string(),
        max_age_days: Some(90),
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: Some(departing_admin.id),
        reviewed_at: Some(laravel::now()),
        review_notes_encrypted: Some(crypt::encrypt_string("Nota do colaborador")?),
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    document_validation::validate(&departing_admin, &mut req, &doc).await?;

    // 1. Member removal scrubs the departed member's review notes, but preserves
    // validation findings (`document_validation_results`) because they belong to the case document.
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm_a.id) & FirmUser::user_id.eq(departing_admin.id))
        .first()
        .await?
        .expect("membership");
    member_removal::remove(&membership).await?;
    let after_member = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(
        after_member.review_notes_encrypted.as_ref().unwrap().as_str(),
        "[removido]"
    );
    let after_member_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req.id))
        .first()
        .await?
        .expect("result");
    assert_ne!(
        after_member_res.summary_encrypted.as_ref().unwrap().as_str(),
        "[removido]"
    );
    assert_eq!(after_member_res.requested_by_id, Some(departing_admin.id));

    // 2. Case sealing scrubs labels and validation findings
    let text = legal_case.text();
    legal_case.write_text(text, true).await?;
    let after_seal = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_seal.label_encrypted.as_str(), "[sigiloso]");
    let seal_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req.id))
        .first()
        .await?
        .expect("result");
    assert_eq!(seal_res.summary_encrypted.as_ref().unwrap().as_str(), "[sigiloso]");
    assert!(seal_res.detected_issue_date.is_none());

    // 3. Key rotation runs cleanly
    app.command("sealed:rotate-keys").await.assert_successful();

    // 4. Case erasure scrubs results & requirements
    let past_closed: civil::Date = "2020-01-01".parse().unwrap();
    laravel::model::update!(legal_case {
        status: "closed".to_string(),
        closed_on: Some(past_closed),
    })
    .await?;
    let today: civil::Date = "2026-12-06".parse().unwrap();
    retention::purge_case(today, &legal_case).await?;
    let after_erase = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_erase.label_encrypted.as_str(), "[eliminado]");

    // 5. Contact erasure (lead) deletes linked requirements and validation results
    let lead = create!(Contact::factory() {
        firm_id: firm_a.id,
        contact_type: "lead",
        name: "Lead Apagado",
    })
    .await?;
    let lead_req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: lead.id,
        vault_document_id: Some(doc.id),
        label_encrypted: crypt::encrypt_string("RG do lead")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "recebido".to_string(),
        manual_validation: true,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;
    create!(DocumentValidationResult {
        firm_id: firm_a.id,
        requirement_id: lead_req.id,
        vault_document_id: doc.id,
        requested_by_id: Some(admin_a.id),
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
    assert!(crm_retention::request_erasure(firm_a.id, lead.id, admin_a.id).await?);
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

    // 6. Client contact erasure/anonymization scrubs requirements & results while keeping row
    let mut client_contact = contact;
    laravel::model::update!(client_contact {
        contact_type: "client".to_string(),
    })
    .await?;
    let client_contact_id = client_contact.id;
    db::query!("UPDATE contacts SET contract_mandate_ended_on = '2020-01-01' WHERE id = {client_contact_id}")
        .update()
        .await?;
    let client_req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: client_contact.id,
        vault_document_id: Some(doc.id),
        label_encrypted: crypt::encrypt_string("RG do cliente")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "recebido".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: Some(crypt::encrypt_string("Nota do cliente")?),
        created_by_id: Some(admin_a.id),
    })
    .await?;
    let client_res = create!(DocumentValidationResult {
        firm_id: firm_a.id,
        requirement_id: client_req.id,
        vault_document_id: doc.id,
        requested_by_id: Some(admin_a.id),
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
    let future_sweep: civil::Date = "2035-01-01".parse().unwrap();
    assert!(crm_retention::sweep_firm(firm_a.id, future_sweep).await? >= 1);
    let scrubbed_client_req = DocumentRequirement::find_or_fail(client_req.id).await?;
    assert_eq!(scrubbed_client_req.label_encrypted.as_str(), "[eliminado]");
    assert_eq!(
        scrubbed_client_req.review_notes_encrypted.as_ref().unwrap().as_str(),
        "[eliminado]"
    );
    let scrubbed_client_res = DocumentValidationResult::find_or_fail(client_res.id).await?;
    assert_eq!(
        scrubbed_client_res.summary_encrypted.as_ref().unwrap().as_str(),
        "[eliminado]"
    );
    assert!(scrubbed_client_res.detected_issue_date.is_none());

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn never_stuck_in_em_validacao_stale_job_guard_and_bounded_output(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(true).await?;

    let mut req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("CNH")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin_a.id),
    })
    .await?;

    let doc_a = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc A",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    let doc_b = store_bytes(
        firm_a.id,
        NewDocument {
            title: "Doc B",
            kind: "other",
            legal_case_id: Some(legal_case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        minimal_pdf(),
    )
    .await?;

    // 1. Provider error never leaves requirement stuck in `em_validacao`
    let failing_provider = Arc::new(ScriptedProvider::new([Err(LlmError::Timeout)]));
    app.swap(RuntimeLlmOverride(Some(failing_provider.clone())));
    document_validation::validate(&admin_a, &mut req, &doc_a).await?;
    let after_err = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_err.status, "requer_atencao");

    // 2. Oversized model output (> 16 KiB) is rejected as error before parsing
    let oversized_provider = Arc::new(ScriptedProvider::new([Ok(AgentCompletion {
        content: "x".repeat(document_validation::MAX_MODEL_OUTPUT_BYTES + 100),
        provider: "fake".to_string(),
        model: "fake-fast-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: None,
        request_id: Some("req-oversized".to_string()),
        continuation: None,
    })]));
    app.swap(RuntimeLlmOverride(Some(oversized_provider)));
    let mut req = after_err;
    document_validation::validate(&admin_a, &mut req, &doc_a).await?;
    let after_oversized = DocumentRequirement::find_or_fail(req.id).await?;
    assert_eq!(after_oversized.status, "requer_atencao");
    let latest_res = DocumentValidationResult::query()
        .filter(DocumentValidationResult::requirement_id.eq(req.id))
        .order_by(DocumentValidationResult::id.desc())
        .first()
        .await?
        .expect("oversized error result");
    assert_eq!(latest_res.outcome, "error");

    // 3. Stale-job guard: attach A -> attach B -> finish A's late job -> requirement still points to B
    let mut req_for_a = after_oversized;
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
    document_validation::execute_validation(&ok_provider, Some(&admin_a), &mut req_for_a, &doc_a, today).await?;
    let still_b = DocumentRequirement::find_or_fail(req_b.id).await?;
    assert_eq!(still_b.vault_document_id, Some(doc_b.id));
    assert_eq!(still_b.status, "recebido");

    // 4. Staff `validado` decision is not overwritten by a late job
    let mut req_decided = still_b;
    laravel::model::update!(req_decided {
        status: "validado".to_string(),
        reviewed_by_id: Some(admin_a.id),
        reviewed_at: Some(laravel::now()),
    })
    .await?;
    let mut stale_snapshot = req_decided.clone();
    stale_snapshot.status = "em_validacao".to_string();
    stale_snapshot.vault_document_id = Some(doc_b.id);
    document_validation::execute_validation(&ok_provider, Some(&admin_a), &mut stale_snapshot, &doc_b, today).await?;
    let still_validado = DocumentRequirement::find_or_fail(req_decided.id).await?;
    assert_eq!(still_validado.status, "validado");

    // 5. Soft-deleted VaultDocument at job time marks `requer_atencao` (never stuck in `em_validacao`)
    let mut req_del = still_validado;
    laravel::model::update!(req_del {
        vault_document_id: Some(doc_a.id),
        status: "em_validacao".to_string(),
    })
    .await?;
    let mut doc_a_mut = VaultDocument::find_or_fail(doc_a.id).await?;
    laravel::model::update!(doc_a_mut {
        deleted_at: Some(laravel::now()),
    })
    .await?;
    document_validation::execute_validation(&ok_provider, Some(&admin_a), &mut req_del, &doc_a_mut, today).await?;
    let after_del = DocumentRequirement::find_or_fail(req_del.id).await?;
    assert_eq!(after_del.status, "requer_atencao");

    Ok(())
}
