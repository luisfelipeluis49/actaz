package agentrouting_test

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/services/agentkind"
	"github.com/luisfelipeluis49/actaz/services/agentrouting"
	"github.com/luisfelipeluis49/actaz/services/agents"
)

// Structural guard: this package must remain data-agnostic and never touch
// case records, sealed text or court credentials.
func TestAgentRoutingCannotReachCaseOrCredentialData(t *testing.T) {
	t.Parallel()
	files, err := filepath.Glob("*.go")
	if err != nil || len(files) == 0 {
		t.Fatalf("no sources: %v", err)
	}
	for _, file := range files {
		if strings.HasSuffix(file, "_test.go") {
			continue
		}
		body, _ := os.ReadFile(file)
		for _, forbidden := range []string{"LegalCase", "legal_cases", "CourtCredential", "court_credentials", "sealed_text", "secrecy_lift_decision"} {
			if strings.Contains(string(body), forbidden) {
				t.Errorf("forbidden identifier %s in %s", forbidden, file)
			}
		}
	}
}

func selectOK(t *testing.T, purpose agentrouting.Purpose, f agentrouting.Features, s agentrouting.FirmSettings, u agentrouting.MonthlyUsage) agentrouting.Decision {
	t.Helper()
	decision, refused := agentrouting.Select(purpose, f, s, u)
	if refused != nil {
		t.Fatalf("unexpected refusal %s", *refused)
	}

	return decision
}

func expect(t *testing.T, got agentrouting.Decision, tier agents.Tier, reason string) {
	t.Helper()
	if got.Tier != tier || got.ReasonCode != reason {
		t.Fatalf("got %s/%s, want %s/%s", got.Tier, got.ReasonCode, tier, reason)
	}
}

func TestDefaultRoutingRulesPerPurposeAndMultimodalSafety(t *testing.T) {
	t.Parallel()
	settings, usage, base := agentrouting.DefaultSettings(), agentrouting.MonthlyUsage{}, agentrouting.DefaultFeatures()
	expect(t, selectOK(t, agentrouting.Classificador, base, settings, usage), agents.TierFast, "default_classifier")
	expect(t, selectOK(t, agentrouting.ValidacaoDocumento, base, settings, usage), agents.TierFast, "default_document_check")
	expect(t, selectOK(t, agentrouting.Transcricao, base, settings, usage), agents.TierFast, "default_transcription")
	expect(t, selectOK(t, agentrouting.Orquestrador, base, settings, usage), agents.TierBalanced, "default_orchestrator")
	expect(t, selectOK(t, agentrouting.Sintetizador, base, settings, usage), agents.TierBalanced, "default_synthesiser")
	expect(t, selectOK(t, agentrouting.ForSubagent(agentkind.Prazos), base, settings, usage), agents.TierFast, "default_subagent_lookup")

	assertMultimodalSafety(t, settings, usage)
}

func assertMultimodalSafety(t *testing.T, settings agentrouting.FirmSettings, usage agentrouting.MonthlyUsage) {
	t.Helper()
	fast := agentrouting.Rapido
	noFast := agentrouting.Features{HasAttachments: true, UserMode: &fast, IsReadOnly: true, MultimodalPerTier: [3]bool{false, true, true}}
	decision := selectOK(t, agentrouting.ForSubagent(agentkind.Documentos), noFast, settings, usage)
	expect(t, decision, agents.TierBalanced, "multimodal_requires_capable_tier")

	// A Fast-only firm cap with no multimodal Fast tier blocks instead of routing to a non-multimodal tier.
	capped := agentrouting.FirmSettings{MaxTier: agents.TierFast}
	if _, refused := agentrouting.Select(agentrouting.Transcricao, noFast, capped, usage); refused == nil || *refused != agentrouting.MultimodalUnsupported {
		t.Fatalf("refusal %v", refused)
	}
}

func TestExplicitModeCapBudgetAndEscalationRules(t *testing.T) {
	t.Parallel()
	usage := agentrouting.MonthlyUsage{}
	processo := agentrouting.ForSubagent(agentkind.Processo)
	assertModeAndCap(t, processo, usage)
	retry := agentrouting.DefaultFeatures()
	retry.RetryCount = 1
	d := selectOK(t, processo, retry, agentrouting.DefaultSettings(), usage)
	if d.Tier != agents.TierBalanced || !d.Escalated || d.ReasonCode != "escalated_after_failure" {
		t.Fatalf("escalation: %+v", d)
	}
	assertBudgetRules(t)
}

func assertModeAndCap(t *testing.T, processo agentrouting.Purpose, usage agentrouting.MonthlyUsage) {
	t.Helper()
	deep := agentrouting.RaciocinioProfundo
	explicit := agentrouting.DefaultFeatures()
	explicit.UserMode = &deep

	d := selectOK(t, processo, explicit, agentrouting.DefaultSettings(), usage)
	if d.Tier != agents.TierReasoning || d.RequestedTier != agents.TierReasoning || d.Capped {
		t.Fatalf("explicit mode: %+v", d)
	}
	d = selectOK(t, processo, explicit, agentrouting.FirmSettings{MaxTier: agents.TierBalanced}, usage)
	if d.Tier != agents.TierBalanced || d.RequestedTier != agents.TierReasoning || !d.Capped || d.ReasonCode != "capped_by_firm_max_tier" {
		t.Fatalf("firm cap: %+v", d)
	}
}

func assertBudgetRules(t *testing.T) {
	t.Helper()
	budget := uint64(1000)
	settings := agentrouting.FirmSettings{MaxTier: agents.TierReasoning, MonthlyTokenBudget: &budget}
	exhausted := agentrouting.MonthlyUsage{TokensUsed: 1000}
	d := selectOK(t, agentrouting.Orquestrador, agentrouting.DefaultFeatures(), settings, exhausted)
	if d.Tier != agents.TierFast || !d.Degraded || d.ReasonCode != "degraded_budget_exhausted" {
		t.Fatalf("degradation: %+v", d)
	}
	write := agentrouting.DefaultFeatures()
	write.IsReadOnly = false
	if _, refused := agentrouting.Select(agentrouting.Orquestrador, write, settings, exhausted); refused == nil || *refused != agentrouting.BudgetExhausted {
		t.Fatalf("a write operation must be refused, got %v", refused)
	}
	complex := agentrouting.Complexo
	hint := agentrouting.DefaultFeatures()
	hint.Classified = &complex
	d = selectOK(t, agentrouting.Orquestrador, hint, agentrouting.DefaultSettings(), agentrouting.MonthlyUsage{})
	expect(t, d, agents.TierReasoning, "classifier_complex_orchestrator")
}
