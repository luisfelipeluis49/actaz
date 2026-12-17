// Package agentrouting is the deterministic automatic model selection and
// routing policy (#55, ADR 0055). It stays strictly data-agnostic: it accepts
// only coarse routing features, firm settings and firm-scoped token usage, and
// never touches case records, sealed text or court credentials.
package agentrouting

import (
	"strings"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/agentkind"
	"github.com/luisfelipeluis49/actaz/services/agents"
)

// Thresholds of the default rules.
const (
	DefaultLargeInputChars    = 12_000
	DefaultMultiStepThreshold = 4
)

// Purpose is the fixed routing purpose of every LLM call in the ERP.
type Purpose struct {
	Name     string
	Subagent agentkind.Subagent
}

// The routing purposes.
var (
	Orquestrador       = Purpose{Name: "orquestrador"}
	Sintetizador       = Purpose{Name: "sintetizador"}
	Classificador      = Purpose{Name: "classificador"}
	ValidacaoDocumento = Purpose{Name: "validacao_documento"}
	Transcricao        = Purpose{Name: "transcricao"}
	Outro              = Purpose{Name: "outro"}
)

// ForSubagent is the purpose of a subagent call.
func ForSubagent(kind agentkind.Subagent) Purpose { return Purpose{Name: "subagente", Subagent: kind} }

// String is the stored purpose, subagente(<type>) for a subagent.
func (p Purpose) String() string {
	if p.Name == "subagente" {
		return "subagente(" + p.Subagent.String() + ")"
	}

	return p.Name
}

func (p Purpose) isSubagent() bool { return p.Name == "subagente" }

// UserMode is the optional mode selected on the Assistente page.
type UserMode string

// The user modes; Automatico is the default.
const (
	Automatico         UserMode = "automatico"
	Rapido             UserMode = "rapido"
	Equilibrado        UserMode = "equilibrado"
	RaciocinioProfundo UserMode = "raciocinio_profundo"
)

// ParseUserMode reads a mode name; blank means Automatico.
func ParseUserMode(value string) (UserMode, bool) {
	switch mode := UserMode(strings.TrimSpace(value)); mode {
	case "", Automatico:
		return Automatico, true
	case Rapido, Equilibrado, RaciocinioProfundo:
		return mode, true
	}

	return "", false
}

// ExplicitTier is the tier a mode forces, or false for Automatico.
func (m UserMode) ExplicitTier() (agents.Tier, bool) {
	tiers := map[UserMode]agents.Tier{Rapido: agents.TierFast, Equilibrado: agents.TierBalanced, RaciocinioProfundo: agents.TierReasoning}
	tier, ok := tiers[m]

	return tier, ok
}

// Complexity is the optional classification of the classifier call.
type Complexity string

// The complexity classes.
const (
	Simples  Complexity = "simples"
	Moderado Complexity = "moderado"
	Complexo Complexity = "complexo"
)

// Features are the coarse, non-sensitive features used to route one call.
type Features struct {
	EstimatedInputChars int
	HasAttachments      bool
	ToolStepsUsed       int
	RetryCount          int
	UserMode            *UserMode
	IsReadOnly          bool
	Classified          *Complexity
	// MultimodalPerTier is the per-tier multimodal support [fast, balanced, reasoning].
	MultimodalPerTier [3]bool
}

// DefaultFeatures are the Rust defaults: read-only, every tier multimodal.
func DefaultFeatures() Features {
	return Features{IsReadOnly: true, MultimodalPerTier: [3]bool{true, true, true}}
}

func (f Features) supportsMultimodal(tier agents.Tier) bool {
	return f.MultimodalPerTier[tierIndex(tier)]
}

// FirmSettings are the firm-level AI routing limits set by an administrator.
type FirmSettings struct {
	MaxTier            agents.Tier
	MonthlyTokenBudget *uint64
	ClassifierEnabled  bool
}

// DefaultSettings allow every tier and set no budget.
func DefaultSettings() FirmSettings { return FirmSettings{MaxTier: agents.TierReasoning} }

// SettingsFromFirm reads the limits from the firm's public identity.
func SettingsFromFirm(firm *models.Firm) FirmSettings {
	identity := firm.SiteIdentity()
	tier, ok := ParseTier(identity.EffectiveAIMaxTier())
	if !ok {
		tier = agents.TierReasoning
	}

	return FirmSettings{MaxTier: tier, MonthlyTokenBudget: identity.AIMonthlyTokenBudget, ClassifierEnabled: identity.AIClassifierEnabled}
}

// MonthlyUsage is the firm's token usage in the current São Paulo month.
type MonthlyUsage struct{ TokensUsed uint64 }

// Decision is the deterministic output of Select for one call.
type Decision struct {
	Tier          agents.Tier
	RequestedTier agents.Tier
	ReasonCode    string
	Capped        bool
	Degraded      bool
	Escalated     bool
}

// Blocked is why a call is refused.
type Blocked string

// The refusal reasons.
const (
	BudgetExhausted       Blocked = "monthly_budget_exhausted"
	MultimodalUnsupported Blocked = "multimodal_tier_blocked"
)

// ErrorCode is the stable machine code stored in the audit.
func (b Blocked) ErrorCode() string { return string(b) }

// MessagePT is the pt-BR message shown to the user.
func (b Blocked) MessagePT() string {
	if b == BudgetExhausted {
		return "O orçamento mensal de tokens de IA do escritório foi atingido e esta operação não permite degradação."
	}

	return "Nenhum modelo permitido pelos limites de IA do escritório suporta anexos multimodais."
}

var tierOrder = []agents.Tier{agents.TierFast, agents.TierBalanced, agents.TierReasoning}

func tierIndex(tier agents.Tier) int {
	for i, candidate := range tierOrder {
		if candidate == tier {
			return i
		}
	}

	return 0
}

// TierLabel is the stored tier name.
func TierLabel(tier agents.Tier) string { return string(tier) }

// ParseTier reads a stored tier name.
func ParseTier(value string) (agents.Tier, bool) {
	tier := agents.Tier(strings.TrimSpace(value))
	for _, candidate := range tierOrder {
		if candidate == tier {
			return tier, true
		}
	}

	return "", false
}
