package sod

import (
	"slices"

	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
)

// Spec describes one rule for the administration page and the profile warnings:
// the two permissions whose holder must not be the same person for one record.
type Spec struct {
	Key             string `json:"key"`
	TitlePT         string `json:"title_pt"`
	DescriptionPT   string `json:"description_pt"`
	RefusalPT       string `json:"refusal_pt"`
	LeftPermission  string `json:"left_permission"`
	RightPermission string `json:"right_permission"`
}

// Rule is the enforcement form of the spec.
func (s Spec) Rule() Rule { return Rule{Key: s.Key, Refusal: s.RefusalPT} }

// ErasureRequestDecide: who drafts an erasure request (LGPD) may not decide it.
var ErasureRequestDecide = Spec{
	Key: "erasure_request_decide", TitlePT: "Abertura e decisão de pedido de eliminação (LGPD)",
	DescriptionPT:  "Quem redige um pedido de eliminação de dados (LGPD) não pode decidir sobre ele.",
	RefusalPT:      "Segregação de funções: quem redigiu o pedido de eliminação não pode decidir sobre ele.",
	LeftPermission: "law.erasure_requests.manage", RightPermission: "law.cases.manage",
}

// Specs lists every rule, in the order of the Rust app.
func Specs() []Spec {
	return slices.Concat(financeSpecs(), billingSpecs(), lawSpecs())
}

func financeSpecs() []Spec {
	return []Spec{
		{"finance_title_settle", "Lançamento e baixa de título financeiro",
			"Quem cadastra um título ou despesa financeira não pode ser quem efetua a baixa/pagamento.",
			"Segregação de funções: quem cadastrou o título financeiro não pode efetuar a baixa.",
			"expense.log", "finance.manage"},
		{"bank_reconciliation_match", "Lançamento financeiro e conciliação bancária",
			"Quem registra um lançamento financeiro não pode ser quem o concilia no extrato bancário.",
			"Segregação de funções: quem registrou o lançamento não pode conciliá-lo no extrato.",
			"finance.manage", "adm.finances.manage"},
		{"timesheet_approve", "Registro e aprovação de horas",
			"Quem lança horas trabalhadas não pode aprovar o próprio apontamento.",
			"Segregação de funções: quem lançou as horas não pode aprovar o próprio apontamento.",
			"timesheet.log", "timesheet.approve"},
	}
}

func billingSpecs() []Spec {
	return []Spec{
		{ProposalApprove.Key, "Elaboração e aprovação de proposta de honorários",
			"Quem elabora uma proposta de honorários não pode aprovar a própria proposta.",
			ProposalApprove.Refusal, "crm.funnel.manage", "law.billing.manage"},
		{"client_funds_release", "Autorização e liberação de valores de cliente",
			"Quem registra a autorização de retenção/repasse de valores de cliente não pode liberar a prestação de contas.",
			"Segregação de funções: quem solicitou/autorizou o repasse de valores do cliente não pode liberá-lo.",
			"finance.manage", "law.billing.manage"},
		{SecrecyLiftDecide.Key, "Registro de levantamento e liberação de processo sigiloso",
			"Quem registra o levantamento do sigilo judicial não pode liberar o processo para todo o escritório.",
			SecrecyLiftDecide.Refusal, "law.cases.sealed.manage", "law.cases.all.view"},
	}
}

func lawSpecs() []Spec {
	return []Spec{
		ErasureRequestDecide,
		{DeadlineDoubleCheck.Key, "Protocolo e dupla checagem de prazo",
			"Quem protocola o cumprimento de um prazo não pode realizar a dupla checagem do próprio protocolo.",
			DeadlineDoubleCheck.Refusal, "law.cases.manage", "law.deadlines.double_check"},
		{DocumentApprove.Key, "Elaboração e aprovação de documento (GED)",
			"O autor de um rascunho de documento não pode ser seu único aprovador quando há outro membro habilitado.",
			DocumentApprove.Refusal, "law.vault.manage", "documentos.gerir_ciclo"},
	}
}

// SpecByKey finds a rule by its stable key.
func SpecByKey(key string) (Spec, bool) {
	for _, spec := range Specs() {
		if spec.Key == key {
			return spec, true
		}
	}

	return Spec{}, false
}

// Conflict is a profile that holds both sides of a rule.
type Conflict struct {
	RuleKey         string `json:"rule_key"`
	TitlePT         string `json:"title_pt"`
	LeftPermission  string `json:"left_permission"`
	RightPermission string `json:"right_permission"`
}

// ProfileConflicts lists the rules whose both permissions appear in keys.
func ProfileConflicts(keys []string) []Conflict {
	held := map[string]bool{}
	for _, key := range keys {
		held[key] = true
	}

	conflicts := []Conflict{}
	for _, s := range Specs() {
		if held[s.LeftPermission] && held[s.RightPermission] {
			conflicts = append(conflicts, Conflict{s.Key, s.TitlePT, s.LeftPermission, s.RightPermission})
		}
	}

	return conflicts
}

// Override is an active firm-level relaxation of a rule.
type Override struct {
	ID              int64     `json:"id" db:"id"`
	FirmID          int64     `json:"firm_id" db:"firm_id"`
	RuleKey         string    `json:"rule_key" db:"rule_key"`
	Justification   string    `json:"justification" db:"justification"`
	RelaxedByUserID int64     `json:"relaxed_by_user_id" db:"relaxed_by_user_id"`
	RelaxedAt       time.Time `json:"relaxed_at" db:"relaxed_at"`
}

// ActiveOverrides lists the firm's relaxed rules, oldest first.
func ActiveOverrides(ctx context.Context, firmID int64) ([]Override, error) {
	rows, err := db.Select[Override](ctx, `SELECT id, firm_id, rule_key, justification, relaxed_by_user_id, relaxed_at
		FROM sod_overrides WHERE firm_id = ? AND revoked_at IS NULL ORDER BY id`, firmID)
	if rows == nil {
		rows = []Override{}
	}

	return rows, err
}

// RestoreRule revokes the active override of rule, if there is one, and logs it.
func RestoreRule(ctx context.Context, firmID, actor int64, rule Rule) error {
	rows, err := db.Select[overrideRow](ctx, `UPDATE sod_overrides SET revoked_at = ?, revoked_by_user_id = ?
		WHERE firm_id = ? AND rule_key = ? AND revoked_at IS NULL RETURNING id`, date.Now(ctx).UTC(), actor, firmID, rule.Key)
	if err != nil || len(rows) == 0 {
		return err
	}

	return log(ctx, firmID, actor, "sod.rule_restored", "SodOverride", rows[0].ID, usedMeta{Rule: rule.Key, OverrideID: rows[0].ID})
}
