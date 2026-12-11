package pages

import "github.com/luisfelipeluis49/actaz/models"

// CalculatorResult is the one result a page shows, tagged with the calculator
// that produced it (`correction`, `severance`, `fee` or `installments`).
type CalculatorResult struct {
	Kind string `json:"kind"`
	Data any    `json:"data"`
}

// Calculators is the props of `Erp/Law/Calculadoras/Index`.
type Calculators struct {
	Firm   models.Firm       `json:"firm"`
	Tab    string            `json:"tab"`
	Result *CalculatorResult `json:"result"`
}

// Component is the page file under resources/js/pages.
func (Calculators) Component() string { return "Erp/Law/Calculadoras/Index" }
