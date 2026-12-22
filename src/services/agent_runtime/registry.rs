//! Fixed registry of specialized ERP subagent types (#52, ADR 0048; #218 workflows; #393 agenda and atendimento).

use serde::{Deserialize, Serialize};

use super::clock;
use super::workflows::LegalWorkflowKey;

mod prompts;

const PROCESSO_TOOLS: &[&str] = &[
    "get_case_summary",
    "buscar_processos",
    "list_case_publications",
    "listar_publicacoes_novas",
    "listar_audiencias",
    "listar_processos_parados",
    "buscar_documentos",
    "buscar_autoridade_juridica",
    "buscar_norma",
    "ler_artigo",
    "propose_case_task",
    "propose_time_entry",
    "propose_vault_draft",
    "propose_firm_memory",
];
const PRAZOS_TOOLS: &[&str] = &[
    "list_case_deadlines",
    "listar_prazos_abertos",
    "buscar_processos",
    "buscar_norma",
    "ler_artigo",
    "propose_case_task",
    "propose_firm_memory",
];
const FINANCEIRO_TOOLS: &[&str] = &[
    "get_case_financial_summary",
    "resumo_financeiro",
    "listar_titulos_abertos",
    "calcular_honorarios",
    "calcular_parcelas",
    "calcular_verbas_rescisorias",
    "buscar_processos",
    "propose_firm_memory",
];
const DOCUMENTOS_TOOLS: &[&str] = &[
    "list_case_documents",
    "buscar_processos",
    "documentos_exigidos",
    "listar_vencimentos",
    "buscar_documentos",
    "buscar_arquivos_externos",
    "buscar_autoridade_juridica",
    "buscar_norma",
    "ler_artigo",
    "propose_vault_draft",
    "propose_firm_memory",
    "propose_import_external_file",
];
const AGENDA_TOOLS: &[&str] = &[
    "listar_agenda",
    "listar_audiencias",
    "listar_prazos_abertos",
    "resumo_horas",
    "buscar_processos",
    "buscar_contatos",
    "propose_appointment",
    "propose_case_task",
    "propose_time_entry",
];
const ATENDIMENTO_TOOLS: &[&str] = &[
    "buscar_contatos",
    "listar_follow_ups",
    "resumo_funil",
    "buscar_processos",
    "listar_agenda",
    "propose_interaction",
    "propose_appointment",
    "propose_case_task",
];
const REVISAO_CONTRATUAL_TOOLS: &[&str] = &[
    "listar_clausulas_playbook",
    "buscar_documentos",
    "buscar_norma",
    "ler_artigo",
    "buscar_autoridade_juridica",
    "propose_vault_draft",
    "propose_case_task",
];
const RESPOSTA_LGPD_TOOLS: &[&str] = &[
    "listar_solicitacoes_lgpd",
    "buscar_norma",
    "ler_artigo",
    "buscar_autoridade_juridica",
    "propose_vault_draft",
    "propose_case_task",
];
const RESUMO_PUBLICACOES_TOOLS: &[&str] = &[
    "get_case_summary",
    "list_case_publications",
    "buscar_norma",
    "ler_artigo",
    "buscar_autoridade_juridica",
    "propose_case_task",
    "propose_vault_draft",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentType {
    Processo,
    Prazos,
    Financeiro,
    Documentos,
    Agenda,
    Atendimento,
    RevisaoContratual,
    RespostaLgpd,
    ResumoPublicacoes,
}

impl SubagentType {
    pub const ALL: [Self; 9] = [
        Self::Processo,
        Self::Prazos,
        Self::Financeiro,
        Self::Documentos,
        Self::Agenda,
        Self::Atendimento,
        Self::RevisaoContratual,
        Self::RespostaLgpd,
        Self::ResumoPublicacoes,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Processo => "processo",
            Self::Prazos => "prazos",
            Self::Financeiro => "financeiro",
            Self::Documentos => "documentos",
            Self::Agenda => "agenda",
            Self::Atendimento => "atendimento",
            Self::RevisaoContratual => "revisao_contratual",
            Self::RespostaLgpd => "resposta_lgpd",
            Self::ResumoPublicacoes => "resumo_publicacoes",
        }
    }

    pub fn from_str_name(value: &str) -> Option<Self> {
        match value.trim() {
            "processo" => Some(Self::Processo),
            "prazos" => Some(Self::Prazos),
            "financeiro" => Some(Self::Financeiro),
            "documentos" => Some(Self::Documentos),
            "agenda" => Some(Self::Agenda),
            "atendimento" => Some(Self::Atendimento),
            "revisao_contratual" => Some(Self::RevisaoContratual),
            "resposta_lgpd" => Some(Self::RespostaLgpd),
            "resumo_publicacoes" => Some(Self::ResumoPublicacoes),
            _ => None,
        }
    }

    pub const fn is_legal_workflow(self) -> bool {
        matches!(
            self,
            Self::RevisaoContratual | Self::RespostaLgpd | Self::ResumoPublicacoes
        )
    }

    pub const fn label_pt(self) -> &'static str {
        match self {
            Self::Processo => "Processo",
            Self::Prazos => "Prazos",
            Self::Financeiro => "Financeiro",
            Self::Documentos => "Documentos",
            Self::Agenda => "Agenda",
            Self::Atendimento => "Atendimento",
            Self::RevisaoContratual => "Revisão Contratual",
            Self::RespostaLgpd => "Resposta LGPD",
            Self::ResumoPublicacoes => "Resumo de Publicações",
        }
    }

    pub const fn allowed_tools(self) -> &'static [&'static str] {
        match self {
            Self::Processo => PROCESSO_TOOLS,
            Self::Prazos => PRAZOS_TOOLS,
            Self::Financeiro => FINANCEIRO_TOOLS,
            Self::Documentos => DOCUMENTOS_TOOLS,
            Self::Agenda => AGENDA_TOOLS,
            Self::Atendimento => ATENDIMENTO_TOOLS,
            Self::RevisaoContratual => REVISAO_CONTRATUAL_TOOLS,
            Self::RespostaLgpd => RESPOSTA_LGPD_TOOLS,
            Self::ResumoPublicacoes => RESUMO_PUBLICACOES_TOOLS,
        }
    }

    /// The agent's instructions, closed by today's date.
    pub fn system_prompt(self) -> String {
        format!("{}\n{}", self.instructions(), clock::date_note())
    }

    const fn instructions(self) -> &'static str {
        match self {
            Self::Processo => prompts::PROCESSO,
            Self::Prazos => prompts::PRAZOS,
            Self::Financeiro => prompts::FINANCEIRO,
            Self::Documentos => prompts::DOCUMENTOS,
            Self::Agenda => prompts::AGENDA,
            Self::Atendimento => prompts::ATENDIMENTO,
            Self::RevisaoContratual => LegalWorkflowKey::RevisaoContratual.spec().system_instructions_pt,
            Self::RespostaLgpd => LegalWorkflowKey::RespostaLgpd.spec().system_instructions_pt,
            Self::ResumoPublicacoes => LegalWorkflowKey::ResumoPublicacoes.spec().system_instructions_pt,
        }
    }
}
