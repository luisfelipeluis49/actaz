// Package sod is the segregation-of-duties check: whoever creates a record may
// not also be the one who completes the next step, unless the firm relaxed the
// rule with a justification. Each module declares the rules it enforces.
package sod

import (
	"context"
	"errors"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Rule is one segregation of duties, named by a stable key.
type Rule struct {
	Key     string
	Refusal string
}

// SecrecyLiftDecide: who records the lifting of a case's secrecy may not release
// the case to the firm.
var SecrecyLiftDecide = Rule{
	Key:     "secrecy_lift_decide",
	Refusal: "Segregação de funções: quem registrou o levantamento do sigilo não pode liberar o processo.",
}

// DocumentApprove: a draft author may not be the sole approver when another
// firm member can manage document lifecycle.
var DocumentApprove = Rule{
	Key:     "document_approve",
	Refusal: "Segregação de funções: o autor do rascunho não pode aprovar o próprio documento quando há outro aprovador no escritório.",
}

// DisposalTwoPerson: who requests document disposal may not approve it.
var DisposalTwoPerson = Rule{
	Key:     "document_disposal_two_person",
	Refusal: "Segregação de funções: quem solicitou a eliminação não pode aprová-la.",
}

// ProposalApprove: the author of a fee proposal may not approve it themselves.
var ProposalApprove = Rule{
	Key:     "proposal_approve",
	Refusal: "Segregação de funções: o autor da proposta de honorários não pode aprová-la.",
}

// DeadlineDoubleCheck: who files a deadline may not double-check their own filing.
var DeadlineDoubleCheck = Rule{
	Key:     "deadline_double_check",
	Refusal: "A conferência deve ser feita por outra pessoa: quem protocolou não pode conferir o próprio protocolo.",
}

// FinanceTitleSettle: whoever created a finance title may not settle or cancel it.
var FinanceTitleSettle = Rule{
	Key:     "finance_title_settle",
	Refusal: "Segregação de funções: quem cadastrou o título financeiro não pode efetuar a baixa.",
}

// ErrRefused is wrapped by the error Enforce returns when the rule applies.
var ErrRefused = errors.New("sod: refused")

type overrideRow struct {
	ID int64 `db:"id"`
}

// Enforce refuses when the actor is also the creator and the firm has not
// relaxed the rule. A relaxed rule is let through and the use is logged; a
// refusal is logged too. The error carries the pt-BR refusal as its message.
func Enforce(ctx context.Context, firmID, actor int64, creator *int64, rule Rule, subjectType string, subjectID int64) error {
	err := CheckInTx(ctx, firmID, actor, creator, rule, subjectType, subjectID)
	if !errors.Is(err, ErrRefused) {
		return err
	}
	if logErr := LogRefusal(ctx, firmID, actor, rule, subjectType, subjectID); logErr != nil {
		return logErr
	}

	return err
}

// CheckInTx evaluates rule inside a transaction: it logs `sod.override_used`
// atomically when relaxed, or returns ErrRefused without writing `sod.refused`
// so callers can persist the refusal log outside the rolled-back transaction.
func CheckInTx(ctx context.Context, firmID, actor int64, creator *int64, rule Rule, subjectType string, subjectID int64) error {
	if creator == nil || *creator != actor {
		return nil
	}
	rows, err := db.Select[overrideRow](ctx,
		"SELECT id FROM sod_overrides WHERE firm_id = ? AND rule_key = ? AND revoked_at IS NULL LIMIT 1", firmID, rule.Key)
	if err != nil {
		return err
	}
	if len(rows) > 0 {
		return log(ctx, firmID, actor, "sod.override_used", subjectType, subjectID, usedMeta{Rule: rule.Key, OverrideID: rows[0].ID})
	}

	return &refusal{message: rule.Refusal}
}

type refusedMeta struct {
	Rule string `json:"rule"`
}

type usedMeta struct {
	Rule       string `json:"rule"`
	OverrideID int64  `json:"override_id"`
}

func log(ctx context.Context, firmID, actor int64, action, subjectType string, subjectID int64, metadata any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actor, Action: action, SubjectType: subjectType, SubjectID: &subjectID, Metadata: metadata,
	})

	return err
}

// refusal is the error of a refused rule.
type refusal struct{ message string }

func (e *refusal) Error() string { return e.message }

// Is makes errors.Is(err, ErrRefused) true.
func (e *refusal) Is(target error) bool { return target == ErrRefused }

// EnforceOnField enforces rule and returns a field validation error (422) on refusal.
func EnforceOnField(ctx context.Context, firmID, actor int64, creator *int64, rule Rule, subjectType string, subjectID int64, field string) error {
	err := Enforce(ctx, firmID, actor, creator, rule, subjectType, subjectID)
	if errors.Is(err, ErrRefused) {
		return httperr.Field(field, err.Error())
	}

	return err
}

// LogRefusal records a `sod.refused` activity entry for rule.
func LogRefusal(ctx context.Context, firmID, actor int64, rule Rule, subjectType string, subjectID int64) error {
	return log(ctx, firmID, actor, "sod.refused", subjectType, subjectID, refusedMeta{Rule: rule.Key})
}

// RelaxRule creates an active firm-level SoD override for rule with a justification.
func RelaxRule(ctx context.Context, firmID, actor int64, rule Rule, justification string) (int64, error) {
	trimmed := strings.TrimSpace(justification)
	if len([]rune(trimmed)) < 10 {
		return 0, httperr.Field("sod", "Informe uma justificativa com pelo menos 10 caracteres para flexibilizar a regra.")
	}
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE sod_overrides SET revoked_at = ?, revoked_by_user_id = ?
		WHERE firm_id = ? AND rule_key = ? AND revoked_at IS NULL`, now, actor, firmID, rule.Key); err != nil {
		return 0, err
	}
	id, err := db.SelectOne[int64](ctx, `INSERT INTO sod_overrides (firm_id, rule_key, justification, relaxed_by_user_id, relaxed_at)
		VALUES (?, ?, ?, ?, ?) RETURNING id`, firmID, rule.Key, trimmed, actor, now)
	if err != nil {
		return 0, err
	}

	return id, log(ctx, firmID, actor, "sod.rule_relaxed", "SodOverride", id, usedMeta{Rule: rule.Key, OverrideID: id})
}
