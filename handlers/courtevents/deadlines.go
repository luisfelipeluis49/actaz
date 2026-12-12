package courtevents

import (
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	engine "github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	msgCourtRef = "Informe o tribunal no formato J.TR do número CNJ (ex.: 8.26 para o TJSP)."
	msgOffset   = "A antecedência deve ser de no máximo 30 dias úteis."
	msgRule     = "Selecione um prazo válido."
)

// DeadlineFields are the form fields every derived deadline shares.
type DeadlineFields struct {
	Rule           string  `json:"rule"`
	Title          string  `json:"title"`
	AssigneeID     *int64  `json:"assignee_id"`
	CourtRef       *string `json:"court_ref"`
	SoftOffsetDays *int    `json:"soft_offset_days"`
}

func (f *DeadlineFields) rules(codes []string) []validation.FieldRules {
	return []validation.FieldRules{
		rule.Field(&f.Rule, rule.Required.Message("Selecione o prazo a criar."), rule.In(codes...).Message(msgRule)),
		rule.Field(&f.Title, rule.Required.Message("Informe o título do prazo."), rule.Max(200).Message(tooLong)),
		rule.Field(&f.CourtRef, rule.Max(40).Message(tooLong)),
		rule.Field(&f.SoftOffsetDays, rule.Required.Message("Informe a antecedência do prazo interno."),
			rule.Min(0).Message("A antecedência não pode ser negativa."), rule.Max(30).Message(msgOffset)),
	}
}

// citedTitle always carries the statute the deadline comes from.
func citedTitle(title, basis string) string {
	title = strings.TrimSpace(title)
	if strings.Contains(title, basis) {
		return title
	}

	return title + " (" + basis + ")"
}

// courtOf is the court a deadline counts in: the explicit J.TR reference, else
// the case's. A reference that names no court is a 422.
func courtOf(explicit *string, c *models.LegalCase) (courtref.Ref, error) {
	if explicit != nil {
		text := strings.TrimSpace(*explicit)
		if _, ok := courtref.Parse(text); text != "" && !ok {
			return courtref.Ref{}, refuse("court_ref", msgCourtRef)
		}
		if text != "" {
			return deadlinecalc.CourtFor(&text, c), nil
		}
	}

	return deadlinecalc.CourtFor(nil, c), nil
}

// checkAssignee refuses a person who is not an active member of the firm.
func checkAssignee(r *web.Request, id *int64) error {
	if id == nil {
		return nil
	}
	active, err := team.IsActiveMember(r, tenancy.FirmID(r), *id)
	if err != nil || active {
		return err
	}

	return refuse("assignee_id", "Selecione um responsável ativo do escritório.")
}

// authorizeDeadline lets only members who manage cases and create deadlines in.
func authorizeDeadline(r *web.Request) error {
	if err := auth.Authorize(r, policies.ManageCourtEvents()); err != nil {
		return err
	}

	return auth.Authorize(r, policies.CreateDeadline())
}

// derived is a deadline the engine computes for a case from a hearing or an
// examination, and the audit entry that records it there.
type derived struct {
	c       *models.LegalCase
	fields  DeadlineFields
	basis   string
	request engine.Request
	actor   int64
	audit   audit
}

// audit is where the creation is logged: the record the deadline came from.
type audit struct {
	action, subject, rule string
	id                    int64
}

// create stores the computed deadline and logs it on its source record.
func (d derived) create(r *web.Request) error {
	deadline, err := deadlinecalc.Create(r, d.c, &d.actor, deadlinecalc.New{
		Title: citedTitle(d.fields.Title, d.basis), AssigneeID: d.fields.AssigneeID, Request: d.request,
	})
	if err != nil {
		return err
	}

	return record(r, d.audit.action, d.audit.subject, d.audit.id, map[string]any{
		"legal_case_id": d.c.ID, "deadline_id": deadline.ID, "rule": d.audit.rule, "legal_basis": d.basis,
	})
}
