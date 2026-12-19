use serde::Serialize;

pub const TEMPLATE_LANGUAGE_PT_BR: &str = "pt_BR";
pub const TEMPLATE_CATEGORY_UTILITY: &str = "UTILITY";
pub const MAX_TEMPLATE_PARAM_LEN: usize = 120;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct TemplateParamSpec {
    pub key: &'static str,
    pub label: &'static str,
    pub placeholder: &'static str,
    pub max_length: usize,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct WhatsappTemplateSpec {
    pub name: &'static str,
    pub category: &'static str,
    pub language: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub body_preview: &'static str,
    pub params: &'static [TemplateParamSpec],
}

const AVISO_CONSULTA_PARAMS: &[TemplateParamSpec] = &[TemplateParamSpec {
    key: "data_hora",
    label: "Data e horário do atendimento",
    placeholder: "Ex.: 20/12/2026 às 14h30",
    max_length: MAX_TEMPLATE_PARAM_LEN,
}];

const LEMBRETE_AUDIENCIA_PARAMS: &[TemplateParamSpec] = &[
    TemplateParamSpec {
        key: "data_hora",
        label: "Data e horário da audiência",
        placeholder: "Ex.: 22/12/2026 às 10h00",
        max_length: MAX_TEMPLATE_PARAM_LEN,
    },
    TemplateParamSpec {
        key: "local_ou_orientacao",
        label: "Modalidade ou orientação",
        placeholder: "Ex.: videoconferência (link no Portal do Cliente)",
        max_length: MAX_TEMPLATE_PARAM_LEN,
    },
];

const CONFIRMACAO_DOCUMENTO_PARAMS: &[TemplateParamSpec] = &[TemplateParamSpec {
    key: "referencia",
    label: "Referência do documento",
    placeholder: "Ex.: comprovante de residência",
    max_length: MAX_TEMPLATE_PARAM_LEN,
}];

const ATUALIZACAO_PORTAL_PARAMS: &[TemplateParamSpec] = &[TemplateParamSpec {
    key: "assunto",
    label: "Assunto resumido (sem dados sigilosos)",
    placeholder: "Ex.: andamento processual",
    max_length: MAX_TEMPLATE_PARAM_LEN,
}];

const LEMBRETE_VENCIMENTO_FATURA_PARAMS: &[TemplateParamSpec] = &[TemplateParamSpec {
    key: "data_vencimento",
    label: "Data de vencimento",
    placeholder: "Ex.: 28/12/2026",
    max_length: 40,
}];

/// Curated neutral `pt_BR` Utility templates (ADR 0057: strictly transactional, no dunning or marketing).
pub const REVIEWED_UTILITY_TEMPLATES: &[WhatsappTemplateSpec] = &[
    WhatsappTemplateSpec {
        name: "aviso_consulta",
        category: TEMPLATE_CATEGORY_UTILITY,
        language: TEMPLATE_LANGUAGE_PT_BR,
        label: "Lembrete de atendimento",
        description: "Confirmação ou lembrete neutro de consulta/reunião agendada.",
        body_preview: "Olá! Lembramos que o seu atendimento no escritório está agendado para {{1}}. Caso precise reagendar, responda a esta mensagem.",
        params: AVISO_CONSULTA_PARAMS,
    },
    WhatsappTemplateSpec {
        name: "lembrete_audiencia",
        category: TEMPLATE_CATEGORY_UTILITY,
        language: TEMPLATE_LANGUAGE_PT_BR,
        label: "Lembrete de audiência",
        description: "Aviso informativo de data, horário e modalidade de audiência.",
        body_preview: "Olá! Informamos que há audiência agendada para {{1}} ({{2}}). Nossa equipe permanece à disposição para orientações.",
        params: LEMBRETE_AUDIENCIA_PARAMS,
    },
    WhatsappTemplateSpec {
        name: "confirmacao_documento",
        category: TEMPLATE_CATEGORY_UTILITY,
        language: TEMPLATE_LANGUAGE_PT_BR,
        label: "Confirmação de documento",
        description: "Confirmação neutra de recebimento de documento enviado pelo cliente.",
        body_preview: "Olá! Confirmamos o recebimento do documento referente a {{1}}. Ele já foi encaminhado à equipe responsável.",
        params: CONFIRMACAO_DOCUMENTO_PARAMS,
    },
    WhatsappTemplateSpec {
        name: "atualizacao_portal",
        category: TEMPLATE_CATEGORY_UTILITY,
        language: TEMPLATE_LANGUAGE_PT_BR,
        label: "Atualização no Portal do Cliente",
        description: "Notificação genérica de atualização disponível no portal, sem expor dados sigilosos.",
        body_preview: "Olá! Há uma nova atualização disponível no Portal do Cliente sobre {{1}}. Acesse o portal com segurança para consultar os detalhes.",
        params: ATUALIZACAO_PORTAL_PARAMS,
    },
    WhatsappTemplateSpec {
        name: "lembrete_vencimento_fatura",
        category: TEMPLATE_CATEGORY_UTILITY,
        language: TEMPLATE_LANGUAGE_PT_BR,
        label: "Lembrete informativo de vencimento",
        description: "Aviso neutro de fatura disponível antes do vencimento (sem cobrança de atraso).",
        body_preview: "Olá! Informamos que a fatura de honorários com vencimento em {{1}} encontra-se disponível no Portal do Cliente.",
        params: LEMBRETE_VENCIMENTO_FATURA_PARAMS,
    },
];

pub fn find_template(name: &str) -> Option<&'static WhatsappTemplateSpec> {
    let trimmed = name.trim();
    REVIEWED_UTILITY_TEMPLATES.iter().find(|spec| spec.name == trimmed)
}

pub fn catalog_json() -> serde_json::Value {
    serde_json::to_value(REVIEWED_UTILITY_TEMPLATES).unwrap_or_else(|_| serde_json::json!([]))
}

/// Validates a template send against the reviewed `pt_BR` Utility catalog and returns sanitized parameters.
pub fn validate_template_send(
    template_name: &str,
    language_code: &str,
    body_params: &[String],
) -> laravel::Result<(&'static WhatsappTemplateSpec, Vec<String>)> {
    if language_code.trim() != TEMPLATE_LANGUAGE_PT_BR {
        return Err(laravel::abort_with(
            422,
            "Somente modelos aprovados no idioma pt_BR são permitidos.",
        ));
    }
    let Some(spec) = find_template(template_name) else {
        return Err(laravel::abort_with(
            422,
            "Modelo não encontrado no catálogo aprovado de utilidade (pt_BR).",
        ));
    };
    if body_params.len() != spec.params.len() {
        return Err(laravel::abort_with(
            422,
            format!(
                "O modelo {} exige exatamente {} parâmetro(s).",
                spec.name,
                spec.params.len()
            ),
        ));
    }
    let sanitized = sanitize_params(spec, body_params)?;
    Ok((spec, sanitized))
}

fn sanitize_params(spec: &WhatsappTemplateSpec, body_params: &[String]) -> laravel::Result<Vec<String>> {
    let mut out = Vec::with_capacity(body_params.len());
    for (raw, param_spec) in body_params.iter().zip(spec.params.iter()) {
        let cleaned = raw.trim();
        if cleaned.is_empty() {
            return Err(laravel::abort_with(
                422,
                format!("Preencha o parâmetro \"{}\".", param_spec.label),
            ));
        }
        if cleaned.chars().count() > param_spec.max_length {
            return Err(laravel::abort_with(
                422,
                format!(
                    "O parâmetro \"{}\" deve ter no máximo {} caracteres.",
                    param_spec.label, param_spec.max_length
                ),
            ));
        }
        if cleaned.chars().any(char::is_control) {
            return Err(laravel::abort_with(
                422,
                format!(
                    "O parâmetro \"{}\" não pode conter quebras de linha ou caracteres de controle.",
                    param_spec.label
                ),
            ));
        }
        out.push(cleaned.to_string());
    }
    Ok(out)
}
