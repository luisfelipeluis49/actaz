//! LLM-facing tool definitions (name, description, JSON schema) for the agent tools.

use super::*;

pub(super) fn tool_definition(name: &str) -> Option<ToolDefinition> {
    let (description, parameters) = case_tool_spec(name)
        .or_else(|| search_tool_spec(name))
        .or_else(|| workflow_tool_spec(name))
        .or_else(|| proposal_tool_spec(name))?;
    Some(ToolDefinition {
        name: name.to_string(),
        description: description.to_string(),
        parameters,
    })
}

fn case_id_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "legal_case_id": {
                "type": "integer",
                "description": "ID do processo no ERP"
            }
        },
        "required": ["legal_case_id"]
    })
}

fn case_tool_spec(name: &str) -> Option<(&'static str, Value)> {
    let description = match name {
        "get_case_summary" => "Lê o resumo cadastral de um processo visível ao usuário.",
        "list_case_publications" => "Lista publicações/intimações recentes vinculadas ao processo.",
        "list_case_deadlines" => "Lista prazos processuais e materiais já calculados deterministicamente pelo sistema.",
        "get_case_financial_summary" => "Lê resumo financeiro do processo (acordos de honorários, eventos e despesas).",
        "list_case_documents" => "Lista apenas os metadados dos documentos do Cofre vinculados ao processo.",
        "documentos_exigidos" => {
            "Lista status e achados de validação dos documentos exigidos do processo (sem conteúdo de arquivos)."
        }
        _ => return None,
    };
    Some((description, case_id_schema()))
}

fn search_tool_spec(name: &str) -> Option<(&'static str, Value)> {
    match name {
        "buscar_documentos" => Some((
            "Busca semântica em documentos do Cofre, processos, publicações e memória do escritório.",
            rag_search_schema(),
        )),
        "buscar_arquivos_externos" => Some((
            "Busca arquivos externos no Microsoft 365 (OneDrive/SharePoint) conectados pelo usuário, retornando apenas metadados.",
            external_search_schema(),
        )),
        "buscar_autoridade_juridica" => Some((
            "Consulta somente leitura no acervo oficial de súmulas, súmulas vinculantes, teses e temas repetitivos/repercussão geral do STF e STJ. Informe apenas o tema jurídico, súmula ou número do tema (nunca dados pessoais de clientes).",
            authority_search_schema(),
        )),
        "buscar_norma" => Some((
            "Consulta somente leitura de leis e normas federais brasileiras no acervo oficial versionado. Informe apenas nome, sigla ou número da norma (nunca dados pessoais de clientes ou números de processo).",
            norm_search_schema(),
        )),
        "ler_artigo" => Some((
            "Lê o texto exato de um artigo (e opcionalmente parágrafo, inciso e alínea) de uma norma federal oficial, retornando data de consulta e avisos de revogação ou redação alterada. Nunca presuma texto quando não encontrado.",
            read_article_schema(),
        )),
        _ => None,
    }
}

fn rag_search_schema() -> Value {
    let string_items = json!({ "type": "string" });
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Consulta semântica" },
            "legal_case_id": { "type": "integer", "description": "ID opcional do processo" },
            "source_types": { "type": "array", "items": string_items }
        },
        "required": ["query"]
    })
}

fn external_search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": { "type": "string", "description": "Termo de busca pelo nome do arquivo" },
            "drive_id": { "type": "string", "description": "ID opcional da biblioteca/drive" }
        },
        "required": ["query"]
    })
}

fn authority_search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Tema jurídico, súmula ou número do tema (apenas termos jurídicos, nunca dados pessoais de clientes)"
            },
            "court": {
                "type": "string",
                "enum": ["STF", "STJ"],
                "description": "Filtro opcional pelo tribunal superior"
            },
            "kind": {
                "type": "string",
                "enum": ["sumula", "sumula_vinculante", "tese", "tema_repetitivo", "repercussao_geral"],
                "description": "Filtro opcional pelo tipo de enunciado"
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": 10,
                "description": "Quantidade máxima de resultados (padrão 5, máximo 10)"
            }
        },
        "required": ["query"]
    })
}

fn norm_search_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Nome, sigla ou número da norma federal (ex.: CPC/2015, LGPD, 13.709). Máximo 200 caracteres; nunca inclua dados pessoais."
            },
            "norm_type": {
                "type": "string",
                "enum": [
                    "constituicao",
                    "lei_complementar",
                    "lei_ordinaria",
                    "decreto_lei",
                    "decreto",
                    "medida_provisoria",
                    "emenda_constitucional"
                ],
                "description": "Filtro opcional pelo tipo de norma"
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": 10,
                "description": "Quantidade máxima de resultados (padrão 5, máximo 10)"
            }
        },
        "required": ["query"]
    })
}

fn read_article_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "norm": {
                "type": "string",
                "description": "Sigla, número ou URN da norma federal (ex.: CPC/2015, LGPD, Lei 13.709/2018)"
            },
            "article": {
                "type": "string",
                "description": "Número do artigo (ex.: 219, Art. 18, 1.179)"
            },
            "paragraph": {
                "type": "string",
                "description": "Parágrafo opcional (ex.: § 1º, 2, único)"
            },
            "inciso": {
                "type": "string",
                "description": "Inciso opcional em algarismos romanos (ex.: I, II, IV)"
            },
            "alinea": {
                "type": "string",
                "description": "Alínea opcional (ex.: a, b)"
            }
        },
        "required": ["norm", "article"]
    })
}

fn workflow_tool_spec(name: &str) -> Option<(&'static str, Value)> {
    match name {
        "listar_clausulas_playbook" => Some((
            "Lista somente leitura das cláusulas ativas da biblioteca/playbook do escritório para revisão contratual.",
            playbook_clauses_schema(),
        )),
        "listar_solicitacoes_lgpd" => Some((
            "Lista somente leitura de metadados estruturados (não sigilosos) das solicitações LGPD de titulares do escritório.",
            lgpd_requests_schema(),
        )),
        _ => None,
    }
}

fn playbook_clauses_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "Termo opcional de busca em título, tags ou texto da cláusula (até 200 caracteres)"
            },
            "category": {
                "type": "string",
                "enum": ["honorarios", "confidencialidade", "foro", "rescisao", "lgpd", "procuracao", "outros"],
                "description": "Filtro opcional pela categoria da cláusula"
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": 15,
                "description": "Quantidade máxima de cláusulas retornadas (padrão 10, máximo 15)"
            }
        }
    })
}

fn lgpd_requests_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "request_id": {
                "type": "integer",
                "description": "ID opcional de uma solicitação LGPD específica do escritório"
            },
            "status": {
                "type": "string",
                "enum": ["recebida", "identidade_pendente", "em_analise", "atendida", "negada_parcial", "negada", "cancelada"],
                "description": "Filtro opcional pelo status da solicitação"
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": 10,
                "description": "Quantidade máxima de solicitações retornadas (padrão 5, máximo 10)"
            }
        }
    })
}

fn proposal_tool_spec(name: &str) -> Option<(&'static str, Value)> {
    match name {
        "propose_case_task" => Some((
            "Propõe a criação de uma tarefa/lembrete vinculada a um processo (requer aprovação humana).",
            propose_case_task_schema(),
        )),
        "propose_vault_draft" => Some((
            "Propõe salvar um rascunho de texto como documento no Cofre vinculado ao processo (requer aprovação humana).",
            propose_vault_draft_schema(),
        )),
        "propose_firm_memory" => Some((
            "Propõe uma nova entrada na Memória do Escritório (requer aprovação humana).",
            propose_firm_memory_schema(),
        )),
        "propose_import_external_file" => Some((
            "Propõe importar um arquivo externo do Microsoft 365 para o Cofre (requer aprovação humana).",
            propose_import_external_file_schema(),
        )),
        _ => None,
    }
}

fn propose_case_task_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "legal_case_id": { "type": "integer", "description": "ID do processo no ERP" },
            "title": { "type": "string", "description": "Título da tarefa (até 255 caracteres)" },
            "description": { "type": "string", "description": "Descrição opcional da tarefa" },
            "priority": { "type": "string", "enum": ["low", "normal", "high"] },
            "due_on": { "type": "string", "description": "Data prevista opcional (YYYY-MM-DD)" }
        },
        "required": ["legal_case_id", "title"]
    })
}

fn propose_vault_draft_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "legal_case_id": { "type": "integer", "description": "ID do processo no ERP" },
            "title": { "type": "string", "description": "Título do documento (até 255 caracteres)" },
            "kind": { "type": "string", "enum": ["contract", "petition", "power_of_attorney", "evidence", "receipt", "other"] },
            "content": { "type": "string", "description": "Texto integral do rascunho" }
        },
        "required": ["legal_case_id", "title", "content"]
    })
}

fn propose_firm_memory_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string", "description": "Título da entrada (até 160 caracteres)" },
            "content": { "type": "string", "description": "Conteúdo da entrada (até 4000 caracteres)" },
            "scope": { "type": "string", "enum": ["firm", "personal"] },
            "legal_case_id": { "type": "integer", "description": "ID opcional do processo relacionado" }
        },
        "required": ["title", "content"]
    })
}

fn propose_import_external_file_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "drive_id": { "type": "string", "description": "ID do drive/biblioteca de origem" },
            "item_id": { "type": "string", "description": "ID do arquivo na origem" },
            "title": { "type": "string", "description": "Título no Cofre (até 255 caracteres)" },
            "kind": { "type": "string", "enum": ["contract", "petition", "power_of_attorney", "evidence", "receipt", "other"] },
            "legal_case_id": { "type": "integer", "description": "ID opcional do processo no ERP" },
            "contact_id": { "type": "integer", "description": "ID opcional do contato no ERP" }
        },
        "required": ["drive_id", "item_id", "title"]
    })
}
