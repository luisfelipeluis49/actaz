// Package courtevents serves "Audiências & Perícias" (Jurídico, #30): the page,
// the dialogs that create, edit and delete hearings and expert examinations,
// the deadlines derived from them and the section of the case dossier.
package courtevents

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/money"
)

const (
	tooLong       = "Use no máximo :max caracteres."
	invalidMoment = "Informe data e hora válidas."
	localFormat   = "2006-01-02T15:04"
)

// authorizeManage gives validation feedback only to members who may manage
// cases; the handlers check the record again.
func authorizeManage(r *web.Request) error { return auth.Authorize(r, policies.ManageCourtEvents()) }

// HearingInput is the hearing dialog; times are São Paulo wall-clock values as
// a `datetime-local` input sends them.
type HearingInput struct {
	LegalCaseID       *int64  `json:"legal_case_id"`
	HearingType       string  `json:"hearing_type"`
	StartsAt          string  `json:"starts_at"`
	EndsAt            *string `json:"ends_at"`
	Mode              string  `json:"mode"`
	Location          *string `json:"location"`
	Link              *string `json:"link"`
	Status            string  `json:"status"`
	ResponsibleUserID *int64  `json:"responsible_user_id"`
	OutcomeNotes      *string `json:"outcome_notes"`
}

// Authorize sends only managers on to validation.
func (HearingInput) Authorize(r *web.Request) error { return authorizeManage(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *HearingInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.LegalCaseID, rule.Required.Message("Selecione o processo.")),
		rule.Field(&f.HearingType, rule.Required.Message("Selecione o tipo de audiência."), rule.In(models.HearingTypes...).Message("Selecione um tipo de audiência válido.")),
		rule.Field(&f.StartsAt, rule.Required.Message("Informe a data e a hora de início."), rule.DateFormat(localFormat).Message(invalidMoment)),
		rule.Field(&f.EndsAt, rule.DateFormat(localFormat).Message(invalidMoment)),
		rule.Field(&f.Mode, rule.Required.Message("Selecione a modalidade."), rule.In(models.HearingModes...).Message("Selecione uma modalidade válida.")),
		rule.Field(&f.Location, rule.Max(500).Message(tooLong)),
		rule.Field(&f.Link, rule.URL.Message("Informe um link válido, começando com http:// ou https://."), rule.Max(500).Message(tooLong)),
		rule.Field(&f.Status, rule.Required.Message("Selecione a situação."), rule.In(models.HearingStatuses...).Message("Selecione uma situação válida.")),
		rule.Field(&f.OutcomeNotes, rule.Max(10000).Message(tooLong)),
	)
}

// ExaminationInput is the expert examination dialog; the fee is a pt-BR amount
// in reais, stored as cents (ADR 0008).
type ExaminationInput struct {
	LegalCaseID          *int64     `json:"legal_case_id"`
	ExpertName           string     `json:"expert_name"`
	Specialty            *string    `json:"specialty"`
	AppointmentOrderDate *date.Date `json:"appointment_order_date"`
	ExaminationAt        *string    `json:"examination_at"`
	ExaminationPlace     *string    `json:"examination_place"`
	ReportDueOn          *date.Date `json:"report_due_on"`
	AssistantExpertName  *string    `json:"assistant_expert_name"`
	Fee                  *string    `json:"fee"`
	Status               string     `json:"status"`
	ResponsibleUserID    *int64     `json:"responsible_user_id"`
	Notes                *string    `json:"notes"`
}

// Authorize sends only managers on to validation.
func (ExaminationInput) Authorize(r *web.Request) error { return authorizeManage(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *ExaminationInput) Rules() validation.Rules {
	const invalidDate = "Informe uma data válida."

	return validation.For(f,
		rule.Field(&f.LegalCaseID, rule.Required.Message("Selecione o processo.")),
		rule.Field(&f.ExpertName, rule.Required.Message("Informe o nome do perito."), rule.Max(255).Message(tooLong)),
		rule.Field(&f.Specialty, rule.Max(255).Message(tooLong)),
		rule.Field(&f.AppointmentOrderDate).Invalid(invalidDate),
		rule.Field(&f.ExaminationAt, rule.DateFormat(localFormat).Message(invalidMoment)),
		rule.Field(&f.ExaminationPlace, rule.Max(500).Message(tooLong)),
		rule.Field(&f.ReportDueOn).Invalid(invalidDate),
		rule.Field(&f.AssistantExpertName, rule.Max(255).Message(tooLong)),
		rule.Field(&f.Fee, rule.Func(func(_ context.Context, field validation.Field) error { return checkFee(f.Fee, field) })),
		rule.Field(&f.Status, rule.Required.Message("Selecione a situação."), rule.In(models.ExaminationStatuses...).Message("Selecione uma situação válida.")),
		rule.Field(&f.Notes, rule.Max(10000).Message(tooLong)),
	)
}

func checkFee(fee *string, field validation.Field) error {
	if fee == nil {
		return nil
	}
	if _, ok := money.ParseBRL(*fee); !ok {
		return field.Fail("Informe o valor em reais, por exemplo 1.234,56.")
	}

	return nil
}
