// Package sod is the segregation-of-duties check: whoever creates a record may
// not also be the one who completes the next step, unless the firm relaxed the
// rule with a justification. Each module declares the rules it enforces.
package sod

import (
	"context"
	"errors"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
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

// ErrRefused is wrapped by the error Enforce returns when the rule applies.
var ErrRefused = errors.New("sod: refused")

type overrideRow struct {
	ID int64 `db:"id"`
}

// Enforce refuses when the actor is also the creator and the firm has not
// relaxed the rule. A relaxed rule is let through and the use is logged; a
// refusal is logged too. The error carries the pt-BR refusal as its message.
func Enforce(ctx context.Context, firmID, actor int64, creator *int64, rule Rule, subjectType string, subjectID int64) error {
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
	if err := log(ctx, firmID, actor, "sod.refused", subjectType, subjectID, refusedMeta{Rule: rule.Key}); err != nil {
		return err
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
