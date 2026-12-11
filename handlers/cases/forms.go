package cases

import (
	"context"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/money"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
)

const tooLong = "Use no máximo :max caracteres."

var (
	statuses  = []string{"active", "suspended", "closed", "archived"}
	caseTypes = []string{"judicial", "extrajudicial"}
	states    = []string{"AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB", "PR", "PE", "PI", "RJ", "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO"}
)

// CaseInput is the create/edit form. Judicial-only fields are dropped by the
// handler for an extrajudicial matter.
type CaseInput struct {
	CaseType             string     `json:"case_type"`
	Title                string     `json:"title"`
	Status               string     `json:"status"`
	CaseNumber           *string    `json:"case_number"`
	Court                *string    `json:"court"`
	CourtUnit            *string    `json:"court_unit"`
	District             *string    `json:"district"`
	State                *string    `json:"state"`
	Instance             *string    `json:"instance"`
	Phase                *string    `json:"phase"`
	PracticeArea         *string    `json:"practice_area"`
	Subject              *string    `json:"subject"`
	OpposingParty        *string    `json:"opposing_party"`
	CauseValue           *string    `json:"cause_value"`
	OpenedOn             *date.Date `json:"opened_on"`
	ClosedOn             *date.Date `json:"closed_on"`
	Description          *string    `json:"description"`
	ContactID            *int64     `json:"contact_id"`
	ResponsibleUserID    *int64     `json:"responsible_user_id"`
	IsSealed             bool       `json:"is_sealed"`
	ConfidentialityLevel *string    `json:"confidentiality_level"`
}

// Authorize gives validation feedback only to members who may manage cases; the
// handlers check the policy again.
func (CaseInput) Authorize(r *web.Request) error { return auth.Authorize(r, policies.CreateCase()) }

// Rules holds the pt-BR messages of the Rust form.
func (f *CaseInput) Rules() validation.Rules {
	upperState(f)

	return validation.For(f, append(identity(f), detail(f)...)...)
}

// upperState is the Rust `uppercase` transform: "sp" is accepted as "SP".
func upperState(f *CaseInput) {
	if f.State != nil {
		upper := strings.ToUpper(strings.TrimSpace(*f.State))
		f.State = &upper
	}
}

func identity(f *CaseInput) []validation.FieldRules {
	return []validation.FieldRules{
		rule.Field(&f.CaseType, rule.Required.Message("Escolha o tipo do caso."), rule.In(caseTypes...).Message("Escolha um tipo de caso válido.")),
		rule.Field(&f.Title, rule.Required.Message("Informe o título do caso."), rule.Max(255).Message(tooLong)),
		rule.Field(&f.Status, rule.Required.Message("Escolha a situação do caso."), rule.In(statuses...).Message("Escolha uma situação válida.")),
		rule.Field(&f.CaseNumber, rule.Max(30).Message(tooLong), rule.Func(func(_ context.Context, field validation.Field) error { return checkNumber(f.CaseNumber, field) })),
		rule.Field(&f.Subject, rule.When(f.CaseType == "extrajudicial", rule.Required.Message("Informe o assunto do caso extrajudicial.")), rule.Max(255).Message(tooLong)),
		rule.Field(&f.OpposingParty, rule.Max(255).Message(tooLong)),
		rule.Field(&f.Description, rule.Max(10000).Message(tooLong)),
		rule.Field(&f.ConfidentialityLevel, rule.In("normal", "confidencial", "sigiloso")),
	}
}

func detail(f *CaseInput) []validation.FieldRules {
	return []validation.FieldRules{
		rule.Field(&f.Court, rule.Max(255).Message(tooLong)),
		rule.Field(&f.CourtUnit, rule.Max(255).Message(tooLong)),
		rule.Field(&f.District, rule.Max(255).Message(tooLong)),
		rule.Field(&f.State, rule.In(states...).Message("Escolha uma UF válida.")),
		rule.Field(&f.Instance, rule.In("first", "second", "superior").Message("Escolha uma instância válida.")),
		rule.Field(&f.Phase, rule.In("knowledge", "appeal", "enforcement", "closed").Message("Escolha uma fase válida.")),
		rule.Field(&f.PracticeArea, rule.Func(func(_ context.Context, field validation.Field) error { return checkArea(f.PracticeArea, field) })),
		rule.Field(&f.CauseValue, rule.Func(func(_ context.Context, field validation.Field) error { return checkAmount(f.CauseValue, field) })),
		rule.Field(&f.OpenedOn).Invalid("Informe uma data válida."),
		rule.Field(&f.ClosedOn, rule.Func(func(_ context.Context, field validation.Field) error { return checkClosing(f, field) })).Invalid("Informe uma data válida."),
	}
}

// checkNumber is the CNJ unique number with the Res. CNJ 65/2008 check digits.
func checkNumber(number *string, field validation.Field) error {
	if number == nil || strings.TrimSpace(*number) == "" {
		return nil
	}
	_, err := cnj.Parse(*number)
	switch err {
	case nil:
		return nil
	case cnj.ErrCheckDigits:
		return field.Fail("Número CNJ inválido: o dígito verificador não confere (Res. CNJ 65/2008, Anexo VIII).")
	default:
		return field.Fail("Informe o número CNJ no formato NNNNNNN-DD.AAAA.J.TR.OOOO.")
	}
}

func checkArea(slug *string, field validation.Field) error {
	if slug == nil {
		return nil
	}
	if _, ok := practiceareas.Find(*slug); !ok {
		return field.Fail("Escolha uma área de atuação válida.")
	}

	return nil
}

func checkAmount(amount *string, field validation.Field) error {
	if amount == nil {
		return nil
	}
	if _, ok := money.ParseBRL(*amount); !ok {
		return field.Fail("Informe o valor em reais, por exemplo 1.234,56.")
	}

	return nil
}

// checkClosing: the closing date may not precede the opening date; skipped when
// either is blank.
func checkClosing(f *CaseInput, field validation.Field) error {
	if f.OpenedOn != nil && f.ClosedOn != nil && f.ClosedOn.Before(*f.OpenedOn) {
		return field.Fail("A data de encerramento deve ser igual ou posterior à data de abertura.")
	}

	return nil
}

// LevelInput changes a case's confidentiality level.
type LevelInput struct {
	ConfidentialityLevel string  `json:"confidentiality_level"`
	Reason               *string `json:"reason"`
}

// Authorize sends guests to the login page before the form is validated.
func (LevelInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules bounds the level and the reason.
func (f *LevelInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ConfidentialityLevel, rule.Required, rule.In("normal", "confidencial")),
		rule.Field(&f.Reason, rule.Max(500)),
	)
}
