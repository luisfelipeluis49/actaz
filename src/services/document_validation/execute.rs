use super::*;

/// Executes the LLM validation inside the background job.
#[inline(never)]
pub async fn execute_validation(
    provider: &dyn LlmProvider,
    user: Option<&User>,
    requirement: &mut DocumentRequirement,
    vault_document: &VaultDocument,
    today: civil::Date,
) -> laravel::Result<()> {
    let requested_by_id = user.map(|u| u.id);
    if requirement.status != "em_validacao" || requirement.vault_document_id != Some(vault_document.id) {
        return Ok(());
    }

    if vault_document.firm_id != requirement.firm_id
        || vault_document.deleted_at.is_some()
        || vault_document.erased_at.is_some()
    {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Documento removido ou eliminado do Cofre.",
        )
        .await?;
        return Ok(());
    }

    let case_access = match user {
        Some(u) => resolve_case(u, requirement.firm_id, requirement.legal_case_id).await?,
        None => resolve_case_for_portal(requirement.firm_id, requirement.legal_case_id).await?,
    };
    match case_access {
        CaseAccess::NotFound => {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "error",
                "requer_atencao",
                false,
                "Processo não encontrado ou sem permissão de visualização.",
            )
            .await?;
            return Ok(());
        }
        CaseAccess::Sealed { .. } => {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "sealed",
                "requer_atencao",
                true,
                "Processo em segredo de justiça: documentos não são enviados ao provedor de IA.",
            )
            .await?;
            return Ok(());
        }
        CaseAccess::Open(_) => {}
    }

    if let Some(doc_case_id) = vault_document.legal_case_id
        && doc_case_id != requirement.legal_case_id
    {
        if let Some(u) = user {
            match resolve_case(u, vault_document.firm_id, doc_case_id).await? {
                CaseAccess::Open(_) => {}
                CaseAccess::Sealed { .. } => {
                    record_non_ai_result_if_current(
                        requirement,
                        vault_document.id,
                        requested_by_id,
                        "sealed",
                        "requer_atencao",
                        true,
                        "Documento vinculado a processo em segredo de justiça.",
                    )
                    .await?;
                    return Ok(());
                }
                CaseAccess::NotFound => {
                    record_non_ai_result_if_current(
                        requirement,
                        vault_document.id,
                        requested_by_id,
                        "error",
                        "requer_atencao",
                        false,
                        "Processo vinculado ao documento não encontrado ou sem permissão.",
                    )
                    .await?;
                    return Ok(());
                }
            }
        } else {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "error",
                "requer_atencao",
                false,
                "Documento vinculado a processo divergente.",
            )
            .await?;
            return Ok(());
        }
    }

    let contact = Contact::query()
        .filter(Contact::firm_id.eq(requirement.firm_id) & Contact::id.eq(requirement.contact_id))
        .first()
        .await?;
    let Some(contact) = contact else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Contato vinculado não encontrado para conferência de titularidade.",
        )
        .await?;
        return Ok(());
    };

    let Ok(bytes) = vault::contents(vault_document).await else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Falha ao ler ou descriptografar o documento no Cofre.",
        )
        .await?;
        return Ok(());
    };
    let Some(media_part) = content_part_for_document(&vault_document.mime_type, &bytes) else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Formato de arquivo não suportado para validação automática por IA.",
        )
        .await?;
        return Ok(());
    };

    let expected_label = expected_kind_label_pt(&requirement.expected_kind);
    let age_hint = match requirement.max_age_days {
        Some(days) => format!(
            "Idade máxima prevista pelo escritório: {days} dias (apenas para referência; o sistema calculará a idade)."
        ),
        None => "Sem limite específico de idade.".to_string(),
    };
    let user_prompt = format!(
        "Analise o documento anexado para conferência cadastral.\n\
         Tipo esperado: {expected_label} ({}).\n\
         Nome do titular esperado (contato): {}\n\
         {age_hint}\n\
         Responda estritamente conforme o esquema JSON. Para qualquer campo que não possa ser determinado com clareza, use \"indeterminado\" (ou null para datas), nunca adivinhe.",
        requirement.expected_kind, contact.name
    );

    let firm = Firm::find(requirement.firm_id).await?;
    let firm_settings = firm.as_ref().map(FirmRoutingSettings::from_firm).unwrap_or_default();
    let usage = FirmMonthlyUsage::load(requirement.firm_id).await?;
    let decision = match agent_routing::select(
        &RoutingPurpose::ValidacaoDocumento,
        &RoutingFeatures {
            estimated_input_chars: bytes.len(),
            has_attachments: true,
            is_read_only: true,
            ..Default::default()
        },
        &firm_settings,
        &usage,
    ) {
        Ok(decision) => decision,
        Err(blocked) => {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "error",
                "requer_atencao",
                false,
                blocked.pt_br_message(),
            )
            .await?;
            return Ok(());
        }
    };

    let request = CompletionRequest {
        tier: decision.tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(
                MessageRole::System,
                "Você é um assistente de triagem documental de um escritório de advocacia brasileiro. \
                 Analise o documento enviado em português (pt-BR). Extraia apenas o que estiver visível. \
                 Para qualquer informação ilegível ou ausente, informe \"indeterminado\" (ou null em datas) e nunca invente dados.",
            )),
            AgentTurn::Message(AgentMessage {
                role: MessageRole::User,
                content: user_prompt.clone(),
                parts: vec![ContentPart::Text { text: user_prompt }, media_part],
            }),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            temperature: Some(0.0),
            max_output_tokens: Some(1024),
            thinking_level: None,
            response_mime_type: Some("application/json".to_string()),
            response_schema: Some(validation_response_schema()),
        },
    };

    let completion = match provider.complete(&request).await {
        Ok(completion) => completion,
        Err(_) => {
            record_non_ai_result_if_current(
                requirement,
                vault_document.id,
                requested_by_id,
                "error",
                "requer_atencao",
                false,
                "Falha ao consultar o provedor de IA para validação do documento.",
            )
            .await?;
            return Ok(());
        }
    };
    let call_tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
    agent_routing::record_usage_event(
        requirement.firm_id,
        &RoutingPurpose::ValidacaoDocumento,
        decision.tier,
        Some(&completion.model),
        call_tokens,
    )
    .await?;

    if completion.content.len() > MAX_MODEL_OUTPUT_BYTES {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Resposta do provedor de IA excedeu o tamanho máximo permitido.",
        )
        .await?;
        return Ok(());
    }

    let Ok(parsed) = serde_json::from_str::<ModelValidationOutput>(completion.content.trim()) else {
        record_non_ai_result_if_current(
            requirement,
            vault_document.id,
            requested_by_id,
            "error",
            "requer_atencao",
            false,
            "Resposta do provedor de IA em formato inesperado; realize conferência manual.",
        )
        .await?;
        return Ok(());
    };

    let eval = evaluate_findings(&requirement.expected_kind, requirement.max_age_days, &parsed, today);
    let next_status = if eval.outcome == "ok" {
        "recebido"
    } else {
        "requer_atencao"
    };

    let issues_json = serde_json::to_string(&eval.issues)?;
    let issues_encrypted = crypt::encrypt_string(&issues_json)?;
    let summary_encrypted = crypt::encrypt_string(&eval.summary)?;
    let firm_id = requirement.firm_id;
    let requirement_id = requirement.id;
    let vault_document_id = vault_document.id;

    let (input_tokens, output_tokens, thought_tokens, total_tokens) = match completion.usage {
        Some(u) => (
            u.input_tokens.map(|v| v as i64),
            u.output_tokens.map(|v| v as i64),
            u.thought_tokens.map(|v| v as i64),
            u.total_tokens.map(|v| v as i64),
        ),
        None => (None, None, None, None),
    };

    db::transaction(async |tx| {
        if lock_is_current(tx, firm_id, requirement_id, vault_document_id).await? {
            update!(requirement {
                vault_document_id: Some(vault_document_id),
                status: next_status.to_string(),
                manual_validation: false,
            })
            .await?;
        }

        create!(DocumentValidationResult {
            firm_id: firm_id,
            requirement_id: requirement_id,
            vault_document_id: vault_document_id,
            requested_by_id: requested_by_id,
            outcome: eval.outcome.to_string(),
            detected_kind: eval.detected_kind,
            kind_matches: eval.kind_matches,
            legibility: eval.legibility,
            detected_issue_date: eval.detected_issue_date,
            detected_expiry_date: eval.detected_expiry_date,
            age_days: eval.age_days,
            within_max_age: eval.within_max_age,
            holder_name_matches: eval.holder_name_matches,
            completeness: eval.completeness,
            confidence: eval.confidence,
            issues_json_encrypted: issues_encrypted,
            summary_encrypted: Some(summary_encrypted),
            provider: Some(completion.provider),
            model: Some(completion.model),
            finish_reason: completion.finish_reason,
            input_tokens: input_tokens,
            output_tokens: output_tokens,
            thought_tokens: thought_tokens,
            total_tokens: total_tokens,
            request_id: completion.request_id,
        })
        .await?;

        Ok(())
    })
    .await
}

pub(super) fn validation_response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "detected_kind": {
                "type": "string",
                "enum": [
                    "rg_cnh",
                    "cpf",
                    "comprovante_residencia",
                    "procuracao",
                    "contrato_social",
                    "certidao",
                    "comprovante_renda",
                    "outro",
                    "indeterminado"
                ]
            },
            "legibility": {
                "type": "string",
                "enum": ["ok", "poor", "unreadable", "indeterminado"]
            },
            "detected_issue_date": {
                "type": ["string", "null"],
                "description": "YYYY-MM-DD ou null"
            },
            "detected_expiry_date": {
                "type": ["string", "null"],
                "description": "YYYY-MM-DD ou null"
            },
            "holder_name_matches": {
                "type": "string",
                "enum": ["match", "mismatch", "indeterminado"]
            },
            "completeness": {
                "type": "string",
                "enum": ["complete", "incomplete", "indeterminado"]
            },
            "confidence": {
                "type": "string",
                "enum": ["high", "medium", "low", "indeterminado"]
            },
            "issues": {
                "type": "array",
                "items": { "type": "string" }
            },
            "summary": {
                "type": "string"
            }
        },
        "required": [
            "detected_kind",
            "legibility",
            "detected_issue_date",
            "detected_expiry_date",
            "holder_name_matches",
            "completeness",
            "confidence",
            "issues",
            "summary"
        ]
    })
}
