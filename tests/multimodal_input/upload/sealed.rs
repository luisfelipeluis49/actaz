use super::*;

pub(super) async fn create_sealed_case(firm: &Firm) -> laravel::Result<LegalCase> {
    let mut sealed_case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let mut text = sealed_case.text();
    text.title = "Caso Sigiloso Multimodal".to_string();
    sealed_case.write_text(text, true).await?;
    Ok(sealed_case)
}

pub(super) async fn assert_sealed_case_upload_rejected(app: &Application, admin: &User, sealed_case_id: i64) {
    // Upload to a sealed case is rejected with 422.
    app.post("/erp/juridico/agentes")
        .acting_as(admin)
        .header("accept", "application/json")
        .form([
            ("prompt", "Analise o anexo deste processo"),
            ("legal_case_id", &sealed_case_id.to_string()),
        ])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "sigiloso.pdf"))
        .await
        .assert_status(422);
}

pub(super) async fn open_case_with_pdf(firm: &Firm, admin: &User) -> laravel::Result<(LegalCase, VaultDocument)> {
    // Defense-in-depth: attach to an open case, then seal it before execution.
    let mut open_case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let mut open_text = open_case.text();
    open_text.title = "Caso que será selado".to_string();
    open_case.write_text(open_text, false).await?;

    let doc = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Anexo sensível",
            kind: "other",
            legal_case_id: Some(open_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
        Some("application/pdf"),
    )
    .await?;
    Ok((open_case, doc))
}

pub(super) async fn start_session_with_attachment_run(
    firm: &Firm,
    admin: &User,
    doc: &VaultDocument,
) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão antes do sigilo".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Leia o documento".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    create!(AgentRunAttachment {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        vault_document_id: doc.id,
        mime_type: doc.mime_type.clone(),
        size_bytes: doc.size_bytes,
    })
    .await?;
    Ok((session, run))
}

pub(super) async fn assert_sealed_run_fails_closed(
    provider: &RecordingProvider,
    admin: &User,
    open_case: &mut LegalCase,
    run: AgentRun,
) -> laravel::Result<()> {
    // Seal the case before the background job runs.
    let text_before_seal = open_case.text();
    open_case.write_text(text_before_seal, true).await?;

    let finished = execute_run_with_budgets(provider, admin, run, RuntimeBudgets::default()).await?;

    assert_eq!(finished.status, "failed");
    assert_eq!(finished.error_code.as_deref(), Some("sealed_attachment_blocked"));
    assert!(
        provider.captured().is_empty(),
        "sealed case attachment must never trigger any provider request"
    );
    Ok(())
}

pub(super) async fn queue_approved_plan_run(
    firm: &Firm,
    admin: &User,
    session: &AgentSession,
    doc: &VaultDocument,
) -> laravel::Result<AgentRun> {
    // Approved-plan runs with attachments must also fail closed when the attachment's case is sealed.
    let approved_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Analise após aprovação do plano".to_string(),
        plan_json_encrypted: Some(r#"[{"agent_type":"pesquisador","objective":"Ler documento anexado"}]"#.to_string(),),
        plan_revision: 1,
        plan_approved_by_id: Some(admin.id),
        plan_approved_at: Some(laravel::now().timestamp()),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    create!(AgentRunAttachment {
        firm_id: firm.id,
        session_id: session.id,
        run_id: approved_run.id,
        vault_document_id: doc.id,
        mime_type: doc.mime_type.clone(),
        size_bytes: doc.size_bytes,
    })
    .await?;
    Ok(approved_run)
}

pub(super) async fn assert_approved_run_fails_closed(
    provider: &RecordingProvider,
    admin: &User,
    approved_run: AgentRun,
) -> laravel::Result<()> {
    let approved_finished = execute_run_with_budgets(provider, admin, approved_run, RuntimeBudgets::default()).await?;
    assert_eq!(approved_finished.status, "failed");
    assert_eq!(
        approved_finished.error_code.as_deref(),
        Some("sealed_attachment_blocked")
    );
    assert!(
        provider.captured().is_empty(),
        "approved plan run with sealed attachment must never trigger any provider request"
    );
    Ok(())
}
