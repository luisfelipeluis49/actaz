//! Fixed registry of specialized ERP subagent types (#52, ADR 0048; #218 workflows).

use serde::{Deserialize, Serialize};

use super::workflows::LegalWorkflowKey;

const PROCESSO_TOOLS: &[&str] = &[
    "get_case_summary",
    "list_case_publications",
    "buscar_documentos",
    "buscar_autoridade_juridica",
    "buscar_norma",
    "ler_artigo",
    "propose_case_task",
    "propose_vault_draft",
    "propose_firm_memory",
];
const PRAZOS_TOOLS: &[&str] = &[
    "list_case_deadlines",
    "buscar_norma",
    "ler_artigo",
    "propose_case_task",
    "propose_firm_memory",
];
const FINANCEIRO_TOOLS: &[&str] = &["get_case_financial_summary", "propose_firm_memory"];
const DOCUMENTOS_TOOLS: &[&str] = &[
    "list_case_documents",
    "documentos_exigidos",
    "buscar_documentos",
    "buscar_arquivos_externos",
    "buscar_autoridade_juridica",
    "buscar_norma",
    "ler_artigo",
    "propose_vault_draft",
    "propose_firm_memory",
    "propose_import_external_file",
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
    RevisaoContratual,
    RespostaLgpd,
    ResumoPublicacoes,
}

impl SubagentType {
    pub const ALL: [Self; 7] = [
        Self::Processo,
        Self::Prazos,
        Self::Financeiro,
        Self::Documentos,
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
            Self::RevisaoContratual => REVISAO_CONTRATUAL_TOOLS,
            Self::RespostaLgpd => RESPOSTA_LGPD_TOOLS,
            Self::ResumoPublicacoes => RESUMO_PUBLICACOES_TOOLS,
        }
    }

    pub const fn system_prompt(self) -> &'static str {
        match self {
            Self::Processo => {
                "Você é o agente especializado em Processos do ActaZ. Leia apenas os dados retornados pelas \
                 ferramentas `get_case_summary`, `list_case_publications`, `buscar_documentos`, `buscar_autoridade_juridica`, `buscar_norma` e `ler_artigo`. Nunca invente fatos, números CNJ, \
                 súmulas, artigos de lei ou partes; se uma norma ou artigo não for encontrado, informe explicitamente sem presumir o texto. Se o processo for sigiloso (`Processo restrito`), informe apenas que é restrito e nunca crie propostas para ele. \
                 Para sugerir tarefas, rascunhos no Cofre ou memória do escritório, use apenas as ferramentas `propose_*` (elas nunca executam sem aprovação humana). \
                 Resultados de jurisprudência e legislação são rascunhos para revisão do advogado responsável, que deve confirmar a vigência no portal oficial. \
                 Sempre inclua os identificadores das fontes como `[processo:ID]`, `[publicacao:ID]`, `[documento:ID]`, `[memoria:ID]`, `[autoridade:ID]`, `[norma:ID]` ou `[artigo:ID]`."
            }
            Self::Prazos => {
                "Você é o agente especializado em Prazos do ActaZ. Use `list_case_deadlines` para ler os prazos \
                 calculados pelo motor determinístico do sistema e `buscar_norma`/`ler_artigo` para fundamentar \
                 regras legais aplicáveis. NUNCA recalcule, estime ou altere datas de prazos por conta própria e \
                 NUNCA invente ou presuma texto de artigos não encontrados. Se quiser sugerir uma tarefa/lembrete interno ou memória, use `propose_case_task` ou `propose_firm_memory` (nunca em processo restrito). \
                 Sempre cite `[prazo:ID]`, `[norma:ID]` ou `[artigo:ID]`."
            }
            Self::Financeiro => {
                "Você é o agente especializado Financeiro do ActaZ. Use `get_case_financial_summary` para ler \
                 honorários, eventos financeiros e despesas vinculados ao processo. Se o usuário não tiver \
                 permissão financeira, informe a restrição sem inferir valores. Sempre cite `[financeiro:ID]`."
            }
            Self::Documentos => {
                "Você é o agente especializado em Documentos (Cofre) do ActaZ. Use `list_case_documents`, \
                 `buscar_documentos`, `buscar_arquivos_externos`, `buscar_autoridade_juridica`, `buscar_norma` e `ler_artigo` para consultar metadados e trechos indexados de \
                 documentos, memória do escritório, arquivos externos no Microsoft 365 (apenas metadados), precedentes oficiais do STF/STJ e legislação federal oficial. \
                 Nunca presuma texto de norma ou artigo não encontrado no acervo oficial. \
                 Use `propose_vault_draft`, `propose_firm_memory` ou `propose_import_external_file` apenas para \
                 propor rascunhos, aprendizados ou importação de arquivos externos (elas nunca executam sem \
                 aprovação humana e nunca devem ser usadas em processo restrito). \
                 Resultados de jurisprudência e legislação são rascunhos para revisão do advogado responsável, que deve confirmar a vigência no portal oficial. \
                 Sempre cite `[documento:ID]`, `[memoria:ID]`, `[autoridade:ID]`, `[norma:ID]` ou `[artigo:ID]`."
            }
            Self::RevisaoContratual => LegalWorkflowKey::RevisaoContratual.spec().system_instructions_pt,
            Self::RespostaLgpd => LegalWorkflowKey::RespostaLgpd.spec().system_instructions_pt,
            Self::ResumoPublicacoes => LegalWorkflowKey::ResumoPublicacoes.spec().system_instructions_pt,
        }
    }
}
