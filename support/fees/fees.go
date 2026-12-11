// Package fees assesses a legal-fee proposal against the CRM rules 11 to 13
// (CED arts. 30, 48 to 50; EOAB art. 22). All amounts are BRL cents. The rules
// are deterministic code, never an LLM (AGENTS.md section 5).
package fees

// Bounds keep rate times quantity exact in the browser's JSON numbers.
const (
	MaxCents int64 = 1_000_000_000_000
	MaxUnits int64 = 1_200
)

// Mode is how the firm charges (EOAB art. 22).
type Mode string

// The six fee modes.
const (
	Fixo                      Mode = "fixo"
	PercentualSobreValorCausa Mode = "percentual_sobre_valor_causa"
	Exito                     Mode = "exito"
	PorHora                   Mode = "por_hora"
	MensalPartido             Mode = "mensal_partido"
	Hibrido                   Mode = "hibrido"
)

// Input is what the proposal form sends. A nil pointer is a value the lawyer
// did not fill.
type Input struct {
	Mode                      *Mode  `json:"mode"`
	FixedCents                *int64 `json:"fixed_cents"`
	ClaimCents                *int64 `json:"claim_cents"`
	BenefitCents              *int64 `json:"benefit_cents"`
	SucumbenciaCents          *int64 `json:"sucumbencia_cents"`
	PercentageBps             *int64 `json:"percentage_bps"`
	Units                     *int64 `json:"units"`
	SuccessInMoney            *bool  `json:"success_in_money"`
	FamilyWithoutEconomicGain bool   `json:"family_without_economic_content"`
	ProBono                   bool   `json:"pro_bono"`
}

// Severity of a finding: a block stops issuance, a warning asks for review.
type Severity string

// The two severities, serialized in upper case as the Rust app did.
const (
	Block Severity = "BLOCK"
	Warn  Severity = "WARN"
)

// Finding is one rule outcome with its legal citation.
type Finding struct {
	Severity Severity `json:"severity"`
	Code     string   `json:"code"`
	Message  string   `json:"message"`
	Citation string   `json:"citation"`
}

// Assessment is the computed fee and every finding. Findings is never nil so
// it serializes as [].
type Assessment struct {
	ContractualCents *int64    `json:"contractual_cents"`
	SuccessCents     *int64    `json:"success_cents"`
	CombinedCents    *int64    `json:"combined_cents"`
	MinimumCents     *int64    `json:"minimum_cents"`
	Findings         []Finding `json:"findings"`
}

// Blocked reports whether any finding blocks issuance.
func (a Assessment) Blocked() bool {
	for _, finding := range a.Findings {
		if finding.Severity == Block {
			return true
		}
	}

	return false
}

// Has reports whether a finding with the code exists.
func (a Assessment) Has(code string) bool {
	for _, finding := range a.Findings {
		if finding.Code == code {
			return true
		}
	}

	return false
}

func (a *Assessment) add(severity Severity, code, message, citation string) {
	a.Findings = append(a.Findings, Finding{severity, code, message, citation})
}

// percentage rounds cents*bps/10000 to the nearest cent, an exact half cent up
// (EOAB art. 22 calculation; the Rust oracle's rule).
func percentage(cents, bps int64) int64 {
	return (cents*bps + 5_000) / 10_000
}

// within returns v when it is set and inside [low, high].
func within(v *int64, low, high int64) *int64 {
	if v == nil || *v < low || *v > high {
		return nil
	}

	return v
}
