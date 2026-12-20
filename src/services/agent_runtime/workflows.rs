//! Versioned Brazilian legal workflows for the ERP Agent Runtime (#218).
//!
//! Workflow structures are adapted and rewritten from scratch for Brazilian law
//! (Código Civil, CPC/2015, LGPD Lei nº 13.709/2018, DJEN/ADR 0013/0016). Every run
//! requires human plan approval (ADR 0050), carries a versioned prompt identifier,
//! and labels its output as a draft for attorney review.

use serde::{Deserialize, Serialize};

use super::registry::SubagentType;

pub const PROMPT_VERSION_V1: &str = "2026-12-20.v1";

pub const LEGAL_REVIEW_STATUS_PENDING: &str = "pending_attorney_review";

pub const DRAFT_DISCLAIMER_PREFIX: &str = "RASCUNHO PARA REVISÃO ADVOCATÍCIA";

pub const DRAFT_DISCLAIMER_PT: &str = "RASCUNHO PARA REVISÃO ADVOCATÍCIA — Gerado por fluxo jurídico assistido; não substitui revisão técnica nem constitui peça protocolável ou envio autorizado.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegalWorkflowKey {
    RevisaoContratual,
    RespostaLgpd,
    ResumoPublicacoes,
}

#[derive(Clone, Copy, Debug)]
pub struct LegalWorkflowSpec {
    pub key: &'static str,
    pub label_pt: &'static str,
    pub description_pt: &'static str,
    pub prompt_version: &'static str,
    pub legal_review_status: &'static str,
    pub requires_case: bool,
    pub draft_disclaimer_pt: &'static str,
    pub subagent_type: SubagentType,
    pub system_instructions_pt: &'static str,
    pub default_prompt_hint_pt: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct LegalWorkflowCatalogItem {
    pub key: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub prompt_version: &'static str,
    pub legal_review_status: &'static str,
    pub requires_case: bool,
    pub draft_disclaimer: &'static str,
    pub default_prompt_hint: &'static str,
}

const REVISAO_CONTRATUAL_SPEC: LegalWorkflowSpec = LegalWorkflowSpec {
    key: "revisao_contratual",
    label_pt: "Revisão contratual (Playbook)",
    description_pt: "Compara o contrato com a biblioteca de cláusulas do escritório (playbook), identifica desvios e propõe rascunho de memorando/redline para revisão advocatícia.",
    prompt_version: PROMPT_VERSION_V1,
    legal_review_status: LEGAL_REVIEW_STATUS_PENDING,
    requires_case: false,
    draft_disclaimer_pt: DRAFT_DISCLAIMER_PT,
    subagent_type: SubagentType::RevisaoContratual,
    system_instructions_pt: "Você executa o fluxo versionado de Revisão Contratual (Playbook) do ActaZ sob o Direito brasileiro (Código Civil, Lei nº 10.406/2002, CPC/2015 e legislação correlata). \
        Consulte obrigatoriamente a biblioteca de cláusulas do escritório com `listar_clausulas_playbook`, documentos do Cofre com `buscar_documentos`, normas oficiais com `buscar_norma`/`ler_artigo` e precedentes com `buscar_autoridade_juridica`. \
        Classifique cada desvio contratual em: conforme ao playbook, desvio negociável ou risco crítico, sugerindo redação alternativa apenas como rascunho. \
        NUNCA invente cláusulas, artigos de lei ou precedentes; se não encontrar no acervo, informe explicitamente. \
        Para sugerir um memorando ou redline no Cofre ou uma tarefa de revisão, utilize exclusivamente `propose_vault_draft` ou `propose_case_task` (sempre sujeitos à aprovação humana). \
        Rotule toda saída como RASCUNHO PARA REVISÃO ADVOCATÍCIA e cite rigorosamente os identificadores exatos retornados pelas ferramentas: `[clausula:ID]`, `[documento:ID]`, `[norma:ID]`, `[artigo:ID]` e `[autoridade:ID]`.",
    default_prompt_hint_pt: "Revise as cláusulas de honorários, confidencialidade, foro e rescisão do contrato frente ao playbook do escritório.",
};

const RESPOSTA_LGPD_SPEC: LegalWorkflowSpec = LegalWorkflowSpec {
    key: "resposta_lgpd",
    label_pt: "Minuta de resposta LGPD (Art. 18)",
    description_pt: "Elabora rascunho de resposta a solicitação de titular (Art. 18 da LGPD) fundamentado nos registros de DSAR do escritório e nos artigos oficiais da Lei nº 13.709/2018.",
    prompt_version: PROMPT_VERSION_V1,
    legal_review_status: LEGAL_REVIEW_STATUS_PENDING,
    requires_case: false,
    draft_disclaimer_pt: DRAFT_DISCLAIMER_PT,
    subagent_type: SubagentType::RespostaLgpd,
    system_instructions_pt: "Você executa o fluxo versionado de Minuta de Resposta LGPD (Art. 18 e Art. 19 da Lei nº 13.709/2018) do ActaZ. \
        Consulte os registros estruturados de solicitações do escritório com `listar_solicitacoes_lgpd` e fundamente cada ponto com `buscar_norma`, `ler_artigo` e `buscar_autoridade_juridica`. \
        Se o usuário não tiver permissão `lgpd.gerir`, informe a restrição sem inferir dados do titular. \
        NUNCA envie respostas automaticamente, NUNCA exponha dados pessoais desnecessários e NUNCA invente artigos da LGPD ou decisões da ANPD. \
        Use `propose_vault_draft` ou `propose_case_task` apenas para propor rascunhos ou tarefas internas sujeitas à aprovação humana. \
        Rotule toda saída como RASCUNHO PARA REVISÃO ADVOCATÍCIA e cite rigorosamente `[lgpd:ID]`, `[norma:ID]`, `[artigo:ID]` e `[autoridade:ID]`.",
    default_prompt_hint_pt: "Elabore minuta de resposta para a solicitação LGPD aberta, indicando a base legal do Art. 18 e o prazo legal aplicável.",
};

const RESUMO_PUBLICACOES_SPEC: LegalWorkflowSpec = LegalWorkflowSpec {
    key: "resumo_publicacoes",
    label_pt: "Resumo de publicações e andamentos (DJEN)",
    description_pt: "Resume publicações capturadas do DJEN e dados cadastrais do processo vinculado, sem calcular, estimar ou alterar prazos processuais ou materiais.",
    prompt_version: PROMPT_VERSION_V1,
    legal_review_status: LEGAL_REVIEW_STATUS_PENDING,
    requires_case: true,
    draft_disclaimer_pt: DRAFT_DISCLAIMER_PT,
    subagent_type: SubagentType::ResumoPublicacoes,
    system_instructions_pt: "Você executa o fluxo versionado de Resumo de Publicações e Andamentos (DJEN) do ActaZ. \
        Leia apenas os dados retornados por `get_case_summary`, `list_case_publications`, `buscar_norma`, `ler_artigo` e `buscar_autoridade_juridica`. \
        Se o processo for sigiloso (`Processo restrito`), informe exclusivamente que o processo é restrito e não crie propostas. \
        REGRA INEGOCIÁVEL: faça apenas resumo informativo das publicações e andamentos — NUNCA calcule, estime, conte dias úteis/corridos ou altere prazos processuais ou materiais (todo prazo é calculado exclusivamente pelo motor determinístico do sistema). \
        Para sugerir uma tarefa interna ou rascunho de síntese no Cofre, utilize apenas `propose_case_task` ou `propose_vault_draft` (sujeitos à aprovação humana). \
        Rotule toda saída como RASCUNHO PARA REVISÃO ADVOCATÍCIA e cite rigorosamente `[processo:ID]`, `[publicacao:ID]`, `[norma:ID]`, `[artigo:ID]` e `[autoridade:ID]`.",
    default_prompt_hint_pt: "Resuma as publicações recentes do DJEN vinculadas ao processo e destaque os pontos de atenção para o advogado responsável.",
};

impl LegalWorkflowKey {
    pub const ALL: [Self; 3] = [Self::RevisaoContratual, Self::RespostaLgpd, Self::ResumoPublicacoes];

    pub const fn as_str(self) -> &'static str {
        self.spec().key
    }

    pub fn from_str_name(value: &str) -> Option<Self> {
        match value.trim() {
            "revisao_contratual" => Some(Self::RevisaoContratual),
            "resposta_lgpd" => Some(Self::RespostaLgpd),
            "resumo_publicacoes" => Some(Self::ResumoPublicacoes),
            _ => None,
        }
    }

    pub const fn spec(self) -> &'static LegalWorkflowSpec {
        match self {
            Self::RevisaoContratual => &REVISAO_CONTRATUAL_SPEC,
            Self::RespostaLgpd => &RESPOSTA_LGPD_SPEC,
            Self::ResumoPublicacoes => &RESUMO_PUBLICACOES_SPEC,
        }
    }
}

pub fn workflow_spec_from_opt(key: Option<&str>) -> Option<&'static LegalWorkflowSpec> {
    key.and_then(LegalWorkflowKey::from_str_name)
        .map(LegalWorkflowKey::spec)
}

pub fn legal_workflow_catalog() -> Vec<LegalWorkflowCatalogItem> {
    LegalWorkflowKey::ALL
        .into_iter()
        .map(|workflow| {
            let spec = workflow.spec();
            LegalWorkflowCatalogItem {
                key: spec.key,
                label: spec.label_pt,
                description: spec.description_pt,
                prompt_version: spec.prompt_version,
                legal_review_status: spec.legal_review_status,
                requires_case: spec.requires_case,
                draft_disclaimer: spec.draft_disclaimer_pt,
                default_prompt_hint: spec.default_prompt_hint_pt,
            }
        })
        .collect()
}

/// Ensures every legal workflow output explicitly carries the attorney-review draft disclaimer.
pub fn ensure_draft_disclaimer(answer: String, workflow_key: Option<&str>) -> String {
    let Some(spec) = workflow_spec_from_opt(workflow_key) else {
        return answer;
    };
    if answer.trim_start().starts_with(DRAFT_DISCLAIMER_PREFIX) {
        return answer;
    }
    format!("{}\n\n{}", spec.draft_disclaimer_pt, answer)
}
