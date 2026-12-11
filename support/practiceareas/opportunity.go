package practiceareas

// Opportunity is the legal field of a lead or an opportunity
// (models::opportunity::PRACTICE_AREAS in the Rust app). The values mirror the
// opportunities_practice_area_check constraint.
//
// TEMPORARY: the CRM port (#273, #276) declares the same set as
// models.PracticeArea. Whichever lands first wins; then delete this type and
// alias it (type Opportunity = models.PracticeArea) so there is one set.
type Opportunity string

// The nine areas the database CHECK allows.
const (
	Civel          Opportunity = "civel"
	Trabalhista    Opportunity = "trabalhista"
	Previdenciario Opportunity = "previdenciario"
	Criminal       Opportunity = "criminal"
	Familia        Opportunity = "familia"
	Tributario     Opportunity = "tributario"
	Empresarial    Opportunity = "empresarial"
	Consumidor     Opportunity = "consumidor"
	Outro          Opportunity = "outro"
)

// Opportunities lists the nine areas in the order of the Rust constant.
var Opportunities = []Opportunity{
	Civel, Trabalhista, Previdenciario, Criminal, Familia, Tributario, Empresarial, Consumidor, Outro,
}

// ParseOpportunity returns the area named by text, if it is one of the nine.
func ParseOpportunity(text string) (Opportunity, bool) {
	for _, area := range Opportunities {
		if string(area) == text {
			return area, true
		}
	}

	return "", false
}
