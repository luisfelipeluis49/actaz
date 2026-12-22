use super::*;

const SYSTEM_PROMPT: &str = "Você é um assistente de triagem documental de um escritório de advocacia brasileiro. \
     Analise o documento enviado em português (pt-BR). Extraia apenas o que estiver visível. \
     Para qualquer informação ilegível ou ausente, informe \"indeterminado\" (ou null em datas) e nunca invente dados.";

/// Why a validation run ended without an AI result.
enum Stop {
    /// The requirement is no longer waiting for this document; nothing is recorded.
    Stale,
    /// Recorded as an `error` result needing attention.
    Error(&'static str),
    /// Recorded as a `sealed` result needing manual review.
    Sealed(&'static str),
}

/// Pipeline failure: either a recorded stop condition or a real error.
enum Halt {
    Stop(Stop),
    Failed(laravel::Error),
}

impl From<laravel::Error> for Halt {
    fn from(error: laravel::Error) -> Self {
        Self::Failed(error)
    }
}

impl From<Stop> for Halt {
    fn from(stop: Stop) -> Self {
        Self::Stop(stop)
    }
}

type Step<T> = Result<T, Halt>;

/// Everything the model call needs, loaded from the contact and the Vault.
struct ModelInput {
    contact_name: String,
    byte_len: usize,
    media_part: ContentPart,
}

/// One validation run for a requirement and its Vault document.
struct Run<'a> {
    requirement: &'a mut DocumentRequirement,
    vault_document: &'a VaultDocument,
    user: Option<&'a User>,
}

/// Executes the LLM validation inside the background job.
#[inline(never)]
pub async fn execute_validation(
    provider: &dyn LlmProvider,
    user: Option<&User>,
    requirement: &mut DocumentRequirement,
    vault_document: &VaultDocument,
    today: civil::Date,
) -> laravel::Result<()> {
    let mut run = Run {
        requirement,
        vault_document,
        user,
    };
    match run.pipeline(provider, today).await {
        Ok(()) | Err(Halt::Stop(Stop::Stale)) => Ok(()),
        Err(Halt::Stop(stop)) => run.record_stop(stop).await,
        Err(Halt::Failed(error)) => Err(error),
    }
}

impl Run<'_> {
    async fn pipeline(&mut self, provider: &dyn LlmProvider, today: civil::Date) -> Step<()> {
        self.ensure_pending()?;
        self.ensure_document_available()?;
        self.ensure_case_open().await?;
        self.ensure_document_case_open().await?;
        let input = self.load_input().await?;
        let (completion, parsed) = self.ask_model(provider, &input).await?;
        let eval = evaluate_findings(
            &self.requirement.expected_kind,
            self.requirement.max_age_days,
            &parsed,
            today,
        );
        Ok(self.persist(eval, completion).await?)
    }

    fn ensure_pending(&self) -> Step<()> {
        let waiting = self.requirement.status == "em_validacao"
            && self.requirement.vault_document_id == Some(self.vault_document.id);
        if waiting { Ok(()) } else { Err(Stop::Stale.into()) }
    }

    fn ensure_document_available(&self) -> Step<()> {
        let doc = self.vault_document;
        if doc.firm_id != self.requirement.firm_id || doc.deleted_at.is_some() || doc.erased_at.is_some() {
            return Err(Stop::Error("Documento removido ou eliminado do Cofre.").into());
        }
        Ok(())
    }

    async fn ensure_case_open(&self) -> Step<()> {
        let (firm_id, case_id) = (self.requirement.firm_id, self.requirement.legal_case_id);
        let access = match self.user {
            Some(u) => resolve_case(u, firm_id, case_id).await?,
            None => resolve_case_for_portal(firm_id, case_id).await?,
        };
        match access {
            CaseAccess::Open(_) => Ok(()),
            CaseAccess::NotFound => {
                Err(Stop::Error("Processo não encontrado ou sem permissão de visualização.").into())
            }
            CaseAccess::Sealed { .. } => Err(Stop::Sealed(SEALED_CASE_MESSAGE).into()),
        }
    }

    /// A document attached to a different case needs that case to be open for the same user.
    async fn ensure_document_case_open(&self) -> Step<()> {
        let Some(doc_case_id) = self.vault_document.legal_case_id else {
            return Ok(());
        };
        if doc_case_id == self.requirement.legal_case_id {
            return Ok(());
        }
        let Some(user) = self.user else {
            return Err(Stop::Error("Documento vinculado a processo divergente.").into());
        };
        match resolve_case(user, self.vault_document.firm_id, doc_case_id).await? {
            CaseAccess::Open(_) => Ok(()),
            CaseAccess::Sealed { .. } => {
                Err(Stop::Sealed("Documento vinculado a processo em segredo de justiça.").into())
            }
            CaseAccess::NotFound => {
                Err(Stop::Error("Processo vinculado ao documento não encontrado ou sem permissão.").into())
            }
        }
    }

    async fn load_input(&self) -> Step<ModelInput> {
        let contact = Contact::query()
            .filter(Contact::firm_id.eq(self.requirement.firm_id) & Contact::id.eq(self.requirement.contact_id))
            .first()
            .await?
            .ok_or(Stop::Error(
                "Contato vinculado não encontrado para conferência de titularidade.",
            ))?;
        let bytes = vault::contents(self.vault_document)
            .await
            .map_err(|_| Stop::Error("Falha ao ler ou descriptografar o documento no Cofre."))?;
        let media_part = content_part_for_document(&self.vault_document.mime_type, &bytes).ok_or(Stop::Error(
            "Formato de arquivo não suportado para validação automática por IA.",
        ))?;
        Ok(ModelInput {
            contact_name: contact.name,
            byte_len: bytes.len(),
            media_part,
        })
    }

    /// Routes, calls the provider and parses its answer.
    async fn ask_model(
        &self,
        provider: &dyn LlmProvider,
        input: &ModelInput,
    ) -> Step<(AgentCompletion, ModelValidationOutput)> {
        let tier = self.route(input.byte_len).await?;
        let request = completion_request(
            tier,
            user_prompt(self.requirement, &input.contact_name),
            input.media_part.clone(),
        );
        let completion = provider
            .complete(&request)
            .await
            .map_err(|_| Stop::Error("Falha ao consultar o provedor de IA para validação do documento."))?;
        let call_tokens = completion.usage.as_ref().and_then(|u| u.total_tokens).unwrap_or(0);
        agent_routing::record_usage_event(
            self.requirement.firm_id,
            &RoutingPurpose::ValidacaoDocumento,
            tier,
            Some(&completion.model),
            call_tokens,
        )
        .await?;
        if completion.content.len() > MAX_MODEL_OUTPUT_BYTES {
            return Err(Stop::Error("Resposta do provedor de IA excedeu o tamanho máximo permitido.").into());
        }
        let parsed = serde_json::from_str::<ModelValidationOutput>(completion.content.trim()).map_err(|_| {
            Stop::Error("Resposta do provedor de IA em formato inesperado; realize conferência manual.")
        })?;
        Ok((completion, parsed))
    }

    async fn route(&self, input_chars: usize) -> Step<ModelTier> {
        let firm = Firm::find(self.requirement.firm_id).await?;
        let firm_settings = firm.as_ref().map(FirmRoutingSettings::from_firm).unwrap_or_default();
        let usage = FirmMonthlyUsage::load(self.requirement.firm_id).await?;
        let features = RoutingFeatures {
            estimated_input_chars: input_chars,
            has_attachments: true,
            is_read_only: true,
            ..Default::default()
        };
        match agent_routing::select(&RoutingPurpose::ValidacaoDocumento, &features, &firm_settings, &usage) {
            Ok(decision) => Ok(decision.tier),
            Err(blocked) => Err(Stop::Error(blocked.pt_br_message()).into()),
        }
    }

    async fn record_stop(&mut self, stop: Stop) -> laravel::Result<()> {
        let (outcome, manual, message) = match stop {
            Stop::Stale => return Ok(()),
            Stop::Error(message) => ("error", false, message),
            Stop::Sealed(message) => ("sealed", true, message),
        };
        record_non_ai_result_if_current(
            self.requirement,
            self.vault_document.id,
            self.user.map(|u| u.id),
            outcome,
            "requer_atencao",
            manual,
            message,
        )
        .await
    }

    async fn persist(&mut self, eval: DeterministicEvaluation, completion: AgentCompletion) -> laravel::Result<()> {
        let result = NewResult {
            vault_document_id: self.vault_document.id,
            requested_by_id: self.user.map(|u| u.id),
            next_status: if eval.outcome == "ok" {
                "recebido"
            } else {
                "requer_atencao"
            },
            manual_validation: false,
            eval,
            meta: ResultMeta::from_completion(completion),
        };
        record_result(self.requirement, result, true).await
    }
}

fn user_prompt(requirement: &DocumentRequirement, contact_name: &str) -> String {
    let expected_label = expected_kind_label_pt(&requirement.expected_kind);
    let age_hint = match requirement.max_age_days {
        Some(days) => format!(
            "Idade máxima prevista pelo escritório: {days} dias (apenas para referência; o sistema calculará a idade)."
        ),
        None => "Sem limite específico de idade.".to_string(),
    };
    format!(
        "Analise o documento anexado para conferência cadastral.\n\
         Tipo esperado: {expected_label} ({}).\n\
         Nome do titular esperado (contato): {contact_name}\n\
         {age_hint}\n\
         Responda estritamente conforme o esquema JSON. Para qualquer campo que não possa ser determinado com clareza, use \"indeterminado\" (ou null para datas), nunca adivinhe.",
        requirement.expected_kind
    )
}

fn completion_request(tier: ModelTier, user_prompt: String, media_part: ContentPart) -> CompletionRequest {
    let user_message = AgentMessage {
        role: MessageRole::User,
        content: user_prompt.clone(),
        parts: vec![ContentPart::Text { text: user_prompt }, media_part],
    };
    CompletionRequest {
        tier,
        turns: vec![
            AgentTurn::Message(AgentMessage::text(MessageRole::System, SYSTEM_PROMPT)),
            AgentTurn::Message(user_message),
        ],
        tools: Vec::new(),
        options: CompletionOptions {
            temperature: Some(0.0),
            max_output_tokens: Some(1024),
            thinking_level: None,
            response_mime_type: Some("application/json".to_string()),
            response_schema: Some(validation_response_schema()),
            budget: Some(JOB_CALL_BUDGET),
        },
    }
}

fn string_enum(values: &[&str]) -> serde_json::Value {
    json!({ "type": "string", "enum": values })
}

fn string_array() -> serde_json::Value {
    json!({ "type": "array", "items": { "type": "string" } })
}

fn nullable_date() -> serde_json::Value {
    json!({ "type": ["string", "null"], "description": "YYYY-MM-DD ou null" })
}

fn validation_response_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "properties": {
            "detected_kind": string_enum(&DETECTED_KINDS),
            "legibility": string_enum(&LEGIBILITY),
            "detected_issue_date": nullable_date(),
            "detected_expiry_date": nullable_date(),
            "holder_name_matches": string_enum(&HOLDER_MATCH),
            "completeness": string_enum(&COMPLETENESS),
            "confidence": string_enum(&CONFIDENCE),
            "issues": string_array(),
            "summary": { "type": "string" }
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
