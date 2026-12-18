use super::*;

#[inline(never)]
pub(super) async fn tool_list_case_publications(
    user: &User,
    firm_id: i64,
    case_id: i64,
) -> laravel::Result<ToolExecutionOutput> {
    let publications = Publication::query()
        .filter(Publication::firm_id.eq(firm_id) & Publication::legal_case_id.eq(Some(case_id)))
        .order_by(Publication::availability_date.desc())
        .limit(20)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for pub_row in publications {
        if !PublicationPolicy::view(user, &pub_row).await {
            continue;
        }
        let (citation, item) = publication_entry(&pub_row);
        citations.push(citation);
        items.push(item);
    }
    Ok(ToolExecutionOutput::for_case(
        json!({ "legal_case_id": case_id, "publications": items }),
        citations,
        case_id,
    ))
}

fn publication_entry(pub_row: &Publication) -> (ToolCitation, Value) {
    let ref_key = format!("publicacao:{}", pub_row.id);
    let citation = ToolCitation {
        ref_key: ref_key.clone(),
        kind: "publicacao".to_string(),
        id: pub_row.id,
        label: format!("Publicação #{} ({})", pub_row.id, pub_row.tribunal),
        href: format!("/erp/juridico/publicacoes/{}", pub_row.id),
    };
    let excerpt: String = pub_row.raw_text.chars().take(400).collect();
    let item = json!({
        "source_ref": ref_key,
        "id": pub_row.id,
        "tribunal": pub_row.tribunal,
        "communication_type": pub_row.communication_type,
        "document_type": pub_row.document_type,
        "availability_date": pub_row.availability_date.to_string(),
        "publication_date": pub_row.publication_date.map(|d| d.to_string()),
        "status": pub_row.status,
        "excerpt": excerpt,
    });
    (citation, item)
}

#[inline(never)]
pub(super) async fn tool_list_case_deadlines(
    user: &User,
    firm_id: i64,
    case_id: i64,
) -> laravel::Result<ToolExecutionOutput> {
    let deadlines = Deadline::query()
        .filter(Deadline::firm_id.eq(firm_id) & Deadline::legal_case_id.eq(case_id))
        .order_by(Deadline::fatal_deadline.asc())
        .limit(30)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for d in deadlines {
        if !DeadlinePolicy::view(user, &d).await {
            continue;
        }
        let (citation, item) = deadline_entry(&d);
        citations.push(citation);
        items.push(item);
    }
    Ok(ToolExecutionOutput::for_case(
        json!({ "legal_case_id": case_id, "deadlines": items }),
        citations,
        case_id,
    ))
}

fn deadline_entry(d: &Deadline) -> (ToolCitation, Value) {
    let ref_key = format!("prazo:{}", d.id);
    let citation = ToolCitation {
        ref_key: ref_key.clone(),
        kind: "prazo".to_string(),
        id: d.id,
        label: format!("Prazo #{}: {}", d.id, d.title),
        href: format!("/erp/juridico/prazos/{}", d.id),
    };
    let rule_version = d
        .calculation
        .as_ref()
        .and_then(|c| c.get("rule_version"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let item = json!({
        "source_ref": ref_key,
        "id": d.id,
        "title": d.title,
        "kind": d.kind,
        "availability_date": d.availability_date.map(|v| v.to_string()),
        "publication_date": d.publication_date.map(|v| v.to_string()),
        "soft_deadline": d.soft_deadline.to_string(),
        "fatal_deadline": d.fatal_deadline.to_string(),
        "workflow_status": d.workflow_status,
        "completed_at": d.completed_at.map(|v| v.to_string()),
        "cancelled_at": d.cancelled_at.map(|v| v.to_string()),
        "rule_version": rule_version,
    });
    (citation, item)
}

#[inline(never)]
pub(super) async fn tool_get_case_financial_summary(
    firm_id: i64,
    open_case: &crate::services::agent_runtime::case_context::OpenCase,
) -> laravel::Result<ToolExecutionOutput> {
    let (agreements_json, events_json, expenses_json) = load_financial_json(firm_id, open_case.id).await?;
    let ref_key = format!("financeiro:{}", open_case.id);
    let citation = ToolCitation {
        ref_key: ref_key.clone(),
        kind: "financeiro".to_string(),
        id: open_case.id,
        label: format!("Financeiro do processo #{}", open_case.id),
        href: format!("/erp/juridico/cases/{}", open_case.id),
    };
    let result = json!({
        "source_ref": ref_key,
        "legal_case_id": open_case.id,
        "currency": open_case.currency,
        "contracted_fee_cents": open_case.contracted_fee_cents,
        "cause_value_cents": open_case.cause_value_cents,
        "agreements": agreements_json,
        "fee_events": events_json,
        "expenses": expenses_json,
    });
    Ok(ToolExecutionOutput::for_case(result, vec![citation], open_case.id))
}

async fn load_financial_json(firm_id: i64, case_id: i64) -> laravel::Result<(Vec<Value>, Vec<Value>, Vec<Value>)> {
    let agreements = CaseFeeAgreement::query()
        .filter(CaseFeeAgreement::firm_id.eq(firm_id) & CaseFeeAgreement::legal_case_id.eq(case_id))
        .order_by(CaseFeeAgreement::id.desc())
        .limit(10)
        .get()
        .await?;
    let events = CaseFeeEvent::query()
        .filter(CaseFeeEvent::firm_id.eq(firm_id) & CaseFeeEvent::legal_case_id.eq(case_id))
        .order_by(CaseFeeEvent::id.desc())
        .limit(20)
        .get()
        .await?;
    let expenses = CaseExpense::query()
        .filter(CaseExpense::firm_id.eq(firm_id) & CaseExpense::legal_case_id.eq(case_id))
        .order_by(CaseExpense::id.desc())
        .limit(20)
        .get()
        .await?;
    Ok((
        agreements.iter().map(fee_agreement_json).collect(),
        events.iter().map(fee_event_json).collect(),
        expenses.iter().map(expense_json).collect(),
    ))
}

fn fee_agreement_json(a: &CaseFeeAgreement) -> Value {
    json!({
        "id": a.id,
        "fee_kind": a.fee_kind,
        "amount_cents": a.amount_cents,
        "success_bps": a.success_bps,
        "minimum_cents": a.minimum_cents,
        "effective_on": a.effective_on.to_string(),
    })
}

fn fee_event_json(e: &CaseFeeEvent) -> Value {
    json!({
        "id": e.id,
        "event_kind": e.event_kind,
        "amount_cents": e.amount_cents,
        "stage": e.stage,
        "recognition_on": e.recognition_on.to_string(),
    })
}

fn expense_json(ex: &CaseExpense) -> Value {
    json!({
        "id": ex.id,
        "incurred_on": ex.incurred_on.to_string(),
        "amount_cents": ex.amount_cents,
        "reimbursable": ex.reimbursable,
        "status": ex.status,
    })
}

#[inline(never)]
pub(super) async fn tool_list_case_documents(
    user: &User,
    firm_id: i64,
    case_id: i64,
) -> laravel::Result<ToolExecutionOutput> {
    let docs = VaultDocument::query()
        .filter(
            VaultDocument::firm_id.eq(firm_id)
                & VaultDocument::legal_case_id.eq(Some(case_id))
                & VaultDocument::deleted_at.is_null()
                & VaultDocument::erased_at.is_null()
                & VaultDocument::confidentiality_level.ne(crate::models::LEVEL_SIGILOSO),
        )
        .order_by(VaultDocument::id.desc())
        .limit(30)
        .get()
        .await?;
    let mut citations = Vec::new();
    let mut items = Vec::new();
    for doc in docs {
        if doc.confidentiality_level == crate::models::LEVEL_SIGILOSO || !doc.is_visible_to(user).await? {
            continue;
        }
        let (citation, item) = document_entry(&doc);
        citations.push(citation);
        items.push(item);
    }
    Ok(ToolExecutionOutput::for_case(
        json!({ "legal_case_id": case_id, "documents": items }),
        citations,
        case_id,
    ))
}

fn document_entry(doc: &VaultDocument) -> (ToolCitation, Value) {
    let ref_key = format!("documento:{}", doc.id);
    let title = crate::services::vault::title(doc).unwrap_or_else(|_| format!("Documento #{}", doc.id));
    let citation = ToolCitation {
        ref_key: ref_key.clone(),
        kind: "documento".to_string(),
        id: doc.id,
        label: format!("Documento #{}: {title}", doc.id),
        href: "/erp/juridico/documentos".to_string(),
    };
    let item = json!({
        "source_ref": ref_key,
        "id": doc.id,
        "title": title,
        "kind": doc.kind,
        "mime_type": doc.mime_type,
        "size_bytes": doc.size_bytes,
        "created_at": doc.created_at.to_string(),
    });
    (citation, item)
}

#[inline(never)]
pub(super) async fn tool_documentos_exigidos(firm_id: i64, case_id: i64) -> laravel::Result<ToolExecutionOutput> {
    use crate::models::DocumentRequirement;
    let reqs = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(firm_id) & DocumentRequirement::legal_case_id.eq(case_id))
        .order_by(DocumentRequirement::id.asc())
        .limit(50)
        .get()
        .await?;

    let mut items = Vec::with_capacity(reqs.len());
    for req in reqs {
        let finding = latest_validation_finding(firm_id, req.id).await?;
        items.push(json!({
            "id": req.id,
            "label": req.label_encrypted.as_str(),
            "expected_kind": req.expected_kind,
            "status": req.status,
            "manual_validation": req.manual_validation,
            "vault_document_id": req.vault_document_id,
            "latest_finding": finding,
        }));
    }

    Ok(ToolExecutionOutput::for_case(
        json!({ "legal_case_id": case_id, "requirements": items }),
        Vec::new(),
        case_id,
    ))
}

async fn latest_validation_finding(firm_id: i64, requirement_id: i64) -> laravel::Result<Option<Value>> {
    use crate::models::DocumentValidationResult as Validation;
    let latest = Validation::query()
        .filter(Validation::firm_id.eq(firm_id) & Validation::requirement_id.eq(requirement_id))
        .order_by(Validation::id.desc())
        .first()
        .await?;
    Ok(latest.map(|res| {
        let issues: Vec<String> = serde_json::from_str(res.issues_json_encrypted.as_str()).unwrap_or_default();
        json!({
            "outcome": res.outcome,
            "detected_kind": res.detected_kind,
            "kind_matches": res.kind_matches,
            "legibility": res.legibility,
            "within_max_age": res.within_max_age,
            "holder_name_matches": res.holder_name_matches,
            "completeness": res.completeness,
            "confidence": res.confidence,
            "issues": issues,
        })
    }))
}
