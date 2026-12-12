// Package calendar serves "Calendário forense" (Jurídico, #25): per-court
// holidays and suspensions with sources and revisions, and the inbox of
// suggested entries a firm approves or rejects.
package calendar

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

const tooLong = "Use no máximo :max caracteres."

const timeFormat = `\A\d{2}:\d{2}\z`

var (
	scopes    = []string{"national", "segment", "tribunal", "unit"}
	appliesTo = []string{"all", "electronic", "physical"}
)

// EntryInput is the form that creates, revises and approves an entry.
type EntryInput struct {
	Scope                  string     `json:"scope"`
	Segment                *int       `json:"segment"`
	CourtID                *int64     `json:"court_id"`
	CourtUnitID            *int64     `json:"court_unit_id"`
	AppliesTo              string     `json:"applies_to"`
	EntryType              string     `json:"entry_type"`
	StartsOn               *date.Date `json:"starts_on"`
	EndsOn                 *date.Date `json:"ends_on"`
	StartsTime             *string    `json:"starts_time"`
	EndsTime               *string    `json:"ends_time"`
	Title                  string     `json:"title"`
	LegalBasis             string     `json:"legal_basis"`
	SourceURL              string     `json:"source_url"`
	ChangeReason           *string    `json:"change_reason"`
	OutageDaytimeMinutes   *int       `json:"outage_daytime_minutes"`
	OutageLateNight        *bool      `json:"outage_late_night"`
	OutageExtensionGranted *bool      `json:"outage_extension_granted"`
	CivilHoliday           *bool      `json:"civil_holiday"`
}

// Authorize sends guests to the login page before the form is validated.
func (EntryInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *EntryInput) Rules() validation.Rules {
	return validation.For(f, append(classification(f), content(f)...)...)
}

func classification(f *EntryInput) []validation.FieldRules {
	return []validation.FieldRules{
		rule.Field(&f.Scope, rule.Required.Message("Selecione o alcance."), rule.In(scopes...).Message("Selecione o alcance.")),
		rule.Field(&f.Segment, rule.Between(1, 9).Message("O segmento deve estar entre 1 e 9.")),
		rule.Field(&f.AppliesTo, rule.Required.Message("Selecione a quais autos se aplica."), rule.In(appliesTo...).Message("Selecione a quais autos se aplica.")),
		rule.Field(&f.EntryType, rule.Required.Message("Selecione o tipo."), rule.In(entryTypes()...).Message("Selecione o tipo.")),
		rule.Field(&f.StartsOn, rule.Required.Message("Informe a data inicial.")),
		rule.Field(&f.EndsOn, rule.Required.Message("Informe a data final.")),
		rule.Field(&f.StartsTime, rule.Regex(timeFormat).Message("Informe o horário no formato HH:MM.")),
		rule.Field(&f.EndsTime, rule.Regex(timeFormat).Message("Informe o horário no formato HH:MM.")),
	}
}

func content(f *EntryInput) []validation.FieldRules {
	return []validation.FieldRules{
		rule.Field(&f.Title, rule.Required.Message("Informe a descrição."), rule.Max(500).Message(tooLong)),
		rule.Field(&f.LegalBasis, rule.Required.Message("Informe o fundamento (ato, número e data)."), rule.Max(500).Message(tooLong)),
		rule.Field(&f.SourceURL,
			rule.Required.Message("Informe o link da fonte oficial (prova do feriado local, Art. 1.003 §6º CPC)."),
			rule.URL.Message("Informe um endereço http(s) válido."), rule.Max(1000).Message(tooLong)),
		rule.Field(&f.ChangeReason, rule.Max(1000).Message(tooLong)),
		rule.Field(&f.OutageDaytimeMinutes,
			rule.Min(0).Message("Os minutos não podem ser negativos."),
			rule.Max(1020).Message("Entre 6h e 23h há no máximo 1020 minutos.")),
	}
}

func entryTypes() []string {
	types := make([]string, 0, len(deadlines.AllEntryTypes))
	for _, t := range deadlines.AllEntryTypes {
		types = append(types, string(t))
	}

	return types
}

// ReasonInput is the optional note of a revocation or a rejection.
type ReasonInput struct {
	Reason *string `json:"reason"`
}

// Authorize sends guests to the login page before the form is validated.
func (ReasonInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR message of the Rust form.
func (f *ReasonInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Reason, rule.Max(1000).Message(tooLong)))
}
