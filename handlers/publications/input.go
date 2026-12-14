package publications

import (
	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"
)

const tooLong = "Use no máximo :max caracteres."

// Filters are the inbox's query string.
type Filters struct {
	Status string `json:"status"`
	Page   int    `json:"page"`
}

// filterKeys are the inbox tabs, in order.
var filterKeys = []string{"pending", "new", "matched", "unmatched", "dismissed", "processed", "all"}

// Rules bounds the filters.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Status, rule.In(filterKeys...)),
		rule.Field(&f.Page, rule.Min(1)),
	)
}

// LinkInput links a publication to a case.
type LinkInput struct {
	LegalCaseID *int64 `json:"legal_case_id"`
}

// Authorize sends guests to the login page before the form is validated.
func (LinkInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR message of the Rust form.
func (f *LinkInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.LegalCaseID, rule.Required.Message("Selecione o processo.")))
}

// DismissalInput gives the reason a publication is dismissed.
type DismissalInput struct {
	Reason string `json:"reason"`
}

// Authorize sends guests to the login page before the form is validated.
func (DismissalInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *DismissalInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Reason, rule.Required.Message("Informe o motivo do descarte."), rule.Max(1000).Message(tooLong)))
}
