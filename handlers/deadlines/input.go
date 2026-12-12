// Package deadlines serves "Prazos" (Jurídico, #23): the open deadlines of the
// firm, the creation form with its live calculation and the stored deadline
// with the trail the engine produced.
package deadlines

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/policies"
	engine "github.com/luisfelipeluis49/actaz/support/deadlines"
)

const tooLong = "Use no máximo :max caracteres."

// StoreInput is the form that creates a deadline.
type StoreInput struct {
	LegalCaseID          *int64     `json:"legal_case_id"`
	Title                string     `json:"title"`
	Kind                 string     `json:"kind"`
	TriggerKind          string     `json:"trigger_kind"`
	TriggerDate          *date.Date `json:"trigger_date"`
	Length               *int       `json:"length"`
	Unit                 string     `json:"unit"`
	DoubledReason        *string    `json:"doubled_reason"`
	SubstantiveNature    *string    `json:"substantive_nature"`
	AlternateTriggerKind *string    `json:"alternate_trigger_kind"`
	AlternateTriggerDate *date.Date `json:"alternate_trigger_date"`
	PersonalIntimation   *bool      `json:"personal_intimation"`
	AssigneeID           *int64     `json:"assignee_id"`
	CourtRef             *string    `json:"court_ref"`
	SoftOffsetDays       *int       `json:"soft_offset_days"`
}

// Authorize gives validation feedback only to members who may create deadlines.
func (StoreInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.CreateDeadline())
}

// Rules holds the pt-BR messages of the Rust form.
func (f *StoreInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.LegalCaseID, rule.Required.Message("Selecione o processo.")),
		rule.Field(&f.Title, rule.Required.Message("Informe o título do prazo."), rule.Max(255).Message(tooLong)),
		rule.Field(&f.Kind, rule.Required.Message("Selecione o tipo de prazo."), rule.In("procedural", "substantive").Message("Selecione o tipo de prazo.")),
		rule.Field(&f.TriggerKind, rule.Required.Message("Selecione o marco inicial."), rule.In(triggerKinds()...).Message("Selecione o marco inicial.")),
		rule.Field(&f.TriggerDate, rule.Required.Message("Informe a data do marco inicial.")),
		rule.Field(&f.Length, rule.Required.Message("Informe a duração do prazo."),
			rule.Min(1).Message("A duração deve ser de pelo menos 1."), rule.Max(engine.MaxLength).Message("A duração deve ser de no máximo 3650.")),
		rule.Field(&f.Unit, rule.Required.Message("Selecione a unidade."), rule.In("business_days", "days", "months", "years").Message("Selecione a unidade.")),
		rule.Field(&f.DoubledReason, rule.In("public_prosecutor", "public_treasury", "public_defender", "co_parties_distinct_counsel")),
		rule.Field(&f.SubstantiveNature, rule.In("judicial", "extrajudicial")),
		rule.Field(&f.AlternateTriggerKind, rule.In(triggerKinds()...)),
		rule.Field(&f.CourtRef, rule.Max(40).Message(tooLong)),
		rule.Field(&f.SoftOffsetDays, rule.Required.Message("Informe a antecedência do prazo interno."),
			rule.Min(0).Message("A antecedência não pode ser negativa."), rule.Max(30).Message("A antecedência deve ser de no máximo 30 dias úteis.")),
	)
}

func triggerKinds() []string {
	return []string{
		string(engine.Availability), string(engine.Publication), string(engine.Intimation), string(engine.TacitElectronic),
		string(engine.Manual), string(engine.ElectronicCitationConfirmed), string(engine.BackwardFromEvent),
	}
}
