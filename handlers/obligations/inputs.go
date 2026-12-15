// Package obligations serves the Vencimentos page and actions (#68, ADR 0067).
package obligations

import (
	"net/http"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

const (
	indexPath = "/erp/juridico/vencimentos"
	maxRows   = 500
)

// Filters validates query parameters for GET /erp/juridico/vencimentos and CSV export.
type Filters struct {
	Kind        *string `json:"kind"`
	Responsible *string `json:"responsible"`
	Case        *string `json:"case"`
	Status      *string `json:"status"`
	Obligation  *int64  `json:"obligation"`
}

// Authorize checks firm membership before reading query params.
func (Filters) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDocumentObligations())
}

// Rules validates filter query parameters.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Kind, rule.Max(40)),
		rule.Field(&f.Responsible, rule.Max(20)),
		rule.Field(&f.Case, rule.Max(20)),
		rule.Field(&f.Status, rule.Max(16)),
	)
}

// ObligationInput validates POST /erp/juridico/vencimentos.
type ObligationInput struct {
	Kind                   string  `json:"kind"`
	Title                  string  `json:"title"`
	Notes                  *string `json:"notes"`
	DueOn                  string  `json:"due_on"`
	RecurrenceKind         *string `json:"recurrence_kind"`
	RecurrenceIntervalDays *string `json:"recurrence_interval_days"`
	RecurrenceEndsOn       *string `json:"recurrence_ends_on"`
	LeadDays               *string `json:"lead_days"`
	LegalCaseID            *string `json:"legal_case_id"`
	ContactID              *string `json:"contact_id"`
	VaultDocumentID        *string `json:"vault_document_id"`
	ResponsibleUserID      *string `json:"responsible_user_id"`
}

// Authorize checks `vencimentos.gerir` before validation.
func (ObligationInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentObligations())
}

// Rules declares field rules; domain checks run in obligations.Create.
func (o *ObligationInput) Rules() validation.Rules {
	return validation.For(o,
		rule.Field(&o.Kind, rule.Required),
		rule.Field(&o.Title, rule.Required),
		rule.Field(&o.DueOn, rule.Required),
	)
}

// ClosingInput validates POST /erp/juridico/vencimentos/{id}/acao.
type ClosingInput struct {
	Action    string  `json:"action"`
	Revision  string  `json:"revision"`
	Reason    *string `json:"reason"`
	NextDueOn *string `json:"next_due_on"`
}

// Authorize passes authenticated firm members; handler checks ActOnDocumentObligation.
func (ClosingInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDocumentObligations())
}

// Rules validates closing input.
func (c *ClosingInput) Rules() validation.Rules {
	return validation.For(c,
		rule.Field(&c.Action, rule.Required),
		rule.Field(&c.Revision, rule.Required),
	)
}

// SnoozeInput validates POST /erp/juridico/vencimentos/{id}/adiamento.
type SnoozeInput struct {
	Revision string `json:"revision"`
	Until    string `json:"until"`
	Reason   string `json:"reason"`
}

// Authorize passes authenticated firm members; handler checks ActOnDocumentObligation.
func (SnoozeInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDocumentObligations())
}

// Rules validates snooze input.
func (s *SnoozeInput) Rules() validation.Rules {
	return validation.For(s,
		rule.Field(&s.Revision, rule.Required),
		rule.Field(&s.Until, rule.Required),
		rule.Field(&s.Reason, rule.Required),
	)
}

// ReassignInput validates POST /erp/juridico/vencimentos/{id}/responsavel.
type ReassignInput struct {
	Revision          string `json:"revision"`
	ResponsibleUserID string `json:"responsible_user_id"`
}

// Authorize checks `vencimentos.gerir` before validation.
func (ReassignInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ManageDocumentObligations())
}

// Rules validates reassign input.
func (ri *ReassignInput) Rules() validation.Rules {
	return validation.For(ri,
		rule.Field(&ri.Revision, rule.Required),
		rule.Field(&ri.ResponsibleUserID, rule.Required),
	)
}

func parseDate(field, value, msg string) (date.Date, error) {
	d, err := date.Parse(strings.TrimSpace(value))
	if err != nil {
		return date.Date{}, httperr.Field(field, msg)
	}

	return d, nil
}

func optionalDate(field string, value *string) (*date.Date, error) {
	if value == nil || strings.TrimSpace(*value) == "" {
		return nil, nil
	}
	d, err := parseDate(field, *value, "Informe uma data válida.")
	if err != nil {
		return nil, err
	}

	return &d, nil
}

func optionalID(field string, value *string) (*int64, error) {
	if value == nil || strings.TrimSpace(*value) == "" {
		return nil, nil
	}
	v, err := strconv.ParseInt(strings.TrimSpace(*value), 10, 64)
	if err != nil {
		return nil, httperr.Field(field, "Selecione uma opção válida.")
	}

	return &v, nil
}

func optionalInt32(field string, value *string) (*int32, error) {
	if value == nil || strings.TrimSpace(*value) == "" {
		return nil, nil
	}
	v, err := strconv.ParseInt(strings.TrimSpace(*value), 10, 32)
	if err != nil {
		return nil, httperr.Field(field, "Informe um número inteiro.")
	}
	n := int32(v)

	return &n, nil
}

func parseRevision(value string) (int64, error) {
	v, err := strconv.ParseInt(strings.TrimSpace(value), 10, 64)
	if err != nil {
		return 0, &web.Error{Status: http.StatusConflict, Message: "Recarregue a página e tente novamente."}
	}

	return v, nil
}
