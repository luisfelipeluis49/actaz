//! Fixed registry of specialized ERP subagent types (#52, ADR 0048).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentType {
    Processo,
    Prazos,
    Financeiro,
    Documentos,
}

impl SubagentType {
    pub const ALL: [Self; 4] = [Self::Processo, Self::Prazos, Self::Financeiro, Self::Documentos];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Processo => "processo",
            Self::Prazos => "prazos",
            Self::Financeiro => "financeiro",
            Self::Documentos => "documentos",
        }
    }

    pub fn from_str_name(value: &str) -> Option<Self> {
        match value.trim() {
            "processo" => Some(Self::Processo),
            "prazos" => Some(Self::Prazos),
            "financeiro" => Some(Self::Financeiro),
            "documentos" => Some(Self::Documentos),
            _ => None,
        }
    }

    pub const fn label_pt(self) -> &'static str {
        match self {
            Self::Processo => "Processo",
            Self::Prazos => "Prazos",
            Self::Financeiro => "Financeiro",
            Self::Documentos => "Documentos",
        }
    }

    pub const fn allowed_tools(self) -> &'static [&'static str] {
        match self {
            Self::Processo => &["get_case_summary", "list_case_publications", "buscar_documentos"],
            Self::Prazos => &["list_case_deadlines"],
            Self::Financeiro => &["get_case_financial_summary"],
            Self::Documentos => &["list_case_documents", "buscar_documentos"],
        }
    }

    pub const fn system_prompt(self) -> &'static str {
        match self {
            Self::Processo => {
                "Você é o agente especializado em Processos do ActaZ. Leia apenas os dados retornados pelas \
                 ferramentas `get_case_summary`, `list_case_publications` e `buscar_documentos`. Nunca invente fatos, números CNJ ou \
                 partes. Se o processo for sigiloso (`Processo restrito`), informe apenas que é restrito. \
                 Sempre inclua os identificadores das fontes como `[processo:ID]`, `[publicacao:ID]`, `[documento:ID]` ou `[memoria:ID]`."
            }
            Self::Prazos => {
                "Você é o agente especializado em Prazos do ActaZ. Use `list_case_deadlines` para ler os prazos \
                 calculados pelo motor determinístico do sistema. NUNCA recalcule, estime ou altere datas de \
                 prazos por conta própria. Sempre cite `[prazo:ID]`."
            }
            Self::Financeiro => {
                "Você é o agente especializado Financeiro do ActaZ. Use `get_case_financial_summary` para ler \
                 honorários, eventos financeiros e despesas vinculados ao processo. Se o usuário não tiver \
                 permissão financeira, informe a restrição sem inferir valores. Sempre cite `[financeiro:ID]`."
            }
            Self::Documentos => {
                "Você é o agente especializado em Documentos (Cofre) do ActaZ. Use `list_case_documents` e \
                 `buscar_documentos` para consultar metadados e trechos indexados de documentos e memória do escritório. \
                 Sempre cite `[documento:ID]` ou `[memoria:ID]`."
            }
        }
    }
}
