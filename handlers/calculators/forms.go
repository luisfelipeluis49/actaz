package calculators

import (
	"go.laravel.com/auth"
	"go.laravel.com/web"
)

// CorrectionForm is the correction and interest calculator. Every field is the
// text the member typed; the handler parses it (pt-BR money, percentages and
// dates) and reports one field error for each.
type CorrectionForm struct {
	Principal    string `json:"principal"`
	Start        string `json:"start"` // yyyy-mm-dd from a date field
	End          string `json:"end"`
	Indices      string `json:"indices"` // one month per line: MM/AAAA | taxa %
	InterestRate string `json:"interest_rate"`
	InterestMode string `json:"interest_mode"` // simple or compound
}

// SeveranceForm is the labour severance calculator.
type SeveranceForm struct {
	Salary      string `json:"salary"`
	Admission   string `json:"admission"`
	Dismissal   string `json:"dismissal"`
	FGTSBalance string `json:"fgts_balance"`
}

// FeeForm is the percentage fee calculator.
type FeeForm struct {
	Base    string `json:"base"`
	Percent string `json:"percent"`
}

// InstallmentForm is the instalment simulator.
type InstallmentForm struct {
	Principal string `json:"principal"`
	Months    string `json:"months"`
	Rate      string `json:"rate"`
	System    string `json:"system"` // price or sac
}

// Authorize sends guests to the login page before the form is read.
func (CorrectionForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Authorize sends guests to the login page before the form is read.
func (SeveranceForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Authorize sends guests to the login page before the form is read.
func (FeeForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Authorize sends guests to the login page before the form is read.
func (InstallmentForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }
