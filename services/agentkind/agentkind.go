// Package agentkind is the fixed registry of specialised ERP subagent types
// (#52, ADR 0048). It is a leaf package so routing and runtime can both use it.
package agentkind

import "strings"

// Subagent is one specialised agent type.
type Subagent string

// The four subagent types.
const (
	Processo   Subagent = "processo"
	Prazos     Subagent = "prazos"
	Financeiro Subagent = "financeiro"
	Documentos Subagent = "documentos"
)

// All lists every subagent type in registry order.
func All() []Subagent { return []Subagent{Processo, Prazos, Financeiro, Documentos} }

// Parse returns the type named by value, or false for an unknown name.
func Parse(value string) (Subagent, bool) {
	for _, kind := range All() {
		if string(kind) == strings.TrimSpace(value) {
			return kind, true
		}
	}

	return "", false
}

// String is the stored name.
func (s Subagent) String() string { return string(s) }

var labels = map[Subagent]string{
	Processo: "Processo", Prazos: "Prazos", Financeiro: "Financeiro", Documentos: "Documentos",
}

// LabelPT is the pt-BR label shown in the UI.
func (s Subagent) LabelPT() string { return labels[s] }

var allowedTools = map[Subagent][]string{
	Processo: {
		"get_case_summary", "list_case_publications", "buscar_documentos",
		"propose_case_task", "propose_vault_draft", "propose_firm_memory",
	},
	Prazos:     {"list_case_deadlines", "propose_case_task", "propose_firm_memory"},
	Financeiro: {"get_case_financial_summary", "propose_firm_memory"},
	Documentos: {
		"list_case_documents", "documentos_exigidos", "buscar_documentos", "buscar_arquivos_externos",
		"propose_vault_draft", "propose_firm_memory", "propose_import_external_file",
	},
}

// AllowedTools lists the tool names the subagent may call.
func (s Subagent) AllowedTools() []string { return append([]string{}, allowedTools[s]...) }

// SystemPrompt is the pt-BR system prompt of the subagent.
func (s Subagent) SystemPrompt() string { return prompts[s] }

var prompts = map[Subagent]string{
	Processo:   "Você é o agente especializado em Processos do ActaZ. Leia apenas os dados retornados pelas ferramentas `get_case_summary`, `list_case_publications` e `buscar_documentos`. Nunca invente fatos, números CNJ ou partes. Se o processo for sigiloso (`Processo restrito`), informe apenas que é restrito e nunca crie propostas para ele. Para sugerir tarefas, rascunhos no Cofre ou memória do escritório, use apenas as ferramentas `propose_*` (elas nunca executam sem aprovação humana). Sempre inclua os identificadores das fontes como `[processo:ID]`, `[publicacao:ID]`, `[documento:ID]` ou `[memoria:ID]`.",
	Prazos:     "Você é o agente especializado em Prazos do ActaZ. Use `list_case_deadlines` para ler os prazos calculados pelo motor determinístico do sistema. NUNCA recalcule, estime ou altere datas de prazos por conta própria. Se quiser sugerir uma tarefa/lembrete interno ou memória, use `propose_case_task` ou `propose_firm_memory` (nunca em processo restrito). Sempre cite `[prazo:ID]`.",
	Financeiro: "Você é o agente especializado Financeiro do ActaZ. Use `get_case_financial_summary` para ler honorários, eventos financeiros e despesas vinculados ao processo. Se o usuário não tiver permissão financeira, informe a restrição sem inferir valores. Sempre cite `[financeiro:ID]`.",
	Documentos: "Você é o agente especializado em Documentos (Cofre) do ActaZ. Use `list_case_documents`, `buscar_documentos` e `buscar_arquivos_externos` para consultar metadados e trechos indexados de documentos, memória do escritório e arquivos externos no Microsoft 365 (apenas metadados). Use `propose_vault_draft`, `propose_firm_memory` ou `propose_import_external_file` apenas para propor rascunhos, aprendizados ou importação de arquivos externos (elas nunca executam sem aprovação humana e nunca devem ser usadas em processo restrito). Sempre cite `[documento:ID]` ou `[memoria:ID]`.",
}
