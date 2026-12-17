package agentrouting

import "github.com/luisfelipeluis49/actaz/services/agents"

func nextTierUp(tier agents.Tier) agents.Tier {
	if tier == agents.TierFast {
		return agents.TierBalanced
	}

	return agents.TierReasoning
}

// defaultRule is the default routing table documented in ADR 0055.
func defaultRule(purpose Purpose, f Features) (agents.Tier, string) {
	complex := f.Classified != nil && *f.Classified == Complexo
	switch {
	case purpose == Classificador:
		return agents.TierFast, "default_classifier"
	case purpose == ValidacaoDocumento:
		return agents.TierFast, "default_document_check"
	case purpose == Transcricao:
		return agents.TierFast, "default_transcription"
	case purpose == Orquestrador:
		return reasoningIf(complex, "classifier_complex_orchestrator", "default_orchestrator")
	case purpose == Sintetizador:
		return reasoningIf(complex, "classifier_complex_synthesiser", "default_synthesiser")
	case purpose.isSubagent():
		return subagentRule(f, complex)
	}

	return otherRule(f)
}

func reasoningIf(complex bool, complexReason, plainReason string) (agents.Tier, string) {
	if complex {
		return agents.TierReasoning, complexReason
	}

	return agents.TierBalanced, plainReason
}

func subagentRule(f Features, complex bool) (agents.Tier, string) {
	switch {
	case f.HasAttachments:
		return agents.TierBalanced, "default_multimodal"
	case complex:
		return agents.TierBalanced, "classifier_complex_subagent"
	case f.EstimatedInputChars >= DefaultLargeInputChars:
		return agents.TierBalanced, "default_large_input"
	case f.ToolStepsUsed >= DefaultMultiStepThreshold:
		return agents.TierBalanced, "default_multi_step"
	}

	return agents.TierFast, "default_subagent_lookup"
}

func otherRule(f Features) (agents.Tier, string) {
	if f.HasAttachments {
		return agents.TierBalanced, "default_multimodal"
	}

	return agents.TierBalanced, "default_other"
}

// userModeRule is the tier of an explicit mode, falling back to the default rule.
func userModeRule(purpose Purpose, f Features) (agents.Tier, string) {
	if f.UserMode != nil {
		reasons := map[UserMode]string{Rapido: "user_mode_fast", Equilibrado: "user_mode_balanced", RaciocinioProfundo: "user_mode_reasoning"}
		if tier, ok := f.UserMode.ExplicitTier(); ok {
			return tier, reasons[*f.UserMode]
		}
	}

	return defaultRule(purpose, f)
}

// multimodalTierWithin prefers the closest tier at or above preferred within
// the cap, otherwise the highest tier below preferred.
func multimodalTierWithin(f Features, preferred, maxTier agents.Tier) (agents.Tier, bool) {
	maxIdx, prefIdx := tierIndex(maxTier), tierIndex(preferred)
	order := []int{}
	for i := prefIdx; i <= maxIdx; i++ {
		order = append(order, i)
	}
	for i := min(prefIdx, maxIdx+1) - 1; i >= 0; i-- {
		order = append(order, i)
	}
	for _, idx := range order {
		if f.supportsMultimodal(tierOrder[idx]) {
			return tierOrder[idx], true
		}
	}

	return "", false
}

// Select deterministically picks the model tier for one LLM call.
func Select(purpose Purpose, f Features, settings FirmSettings, usage MonthlyUsage) (Decision, *Blocked) {
	tier, reason := userModeRule(purpose, f)
	escalated := f.RetryCount > 0
	if escalated {
		tier, reason = nextTierUp(tier), "escalated_after_failure"
	}
	d := Decision{Tier: tier, ReasonCode: reason, Escalated: escalated}
	if refused := d.applyMultimodal(f, agents.TierReasoning); refused != nil {
		return Decision{}, refused
	}
	if refused := d.finish(f, settings, usage); refused != nil {
		return Decision{}, refused
	}

	return d, nil
}

// finish applies the firm cap, the multimodal re-check and the monthly budget.
func (d *Decision) finish(f Features, settings FirmSettings, usage MonthlyUsage) *Blocked {
	d.RequestedTier = d.Tier
	d.applyCap(settings.MaxTier)
	if refused := d.recheckMultimodal(f, settings.MaxTier); refused != nil {
		return refused
	}

	return d.applyBudget(f, settings, usage)
}

func blocked(reason Blocked) *Blocked { return &reason }

// applyMultimodal never routes multimodal input to a non-multimodal tier.
func (d *Decision) applyMultimodal(f Features, maxTier agents.Tier) *Blocked {
	if !f.HasAttachments || f.supportsMultimodal(d.Tier) {
		return nil
	}
	capable, ok := multimodalTierWithin(f, d.Tier, maxTier)
	if !ok {
		return blocked(MultimodalUnsupported)
	}
	d.Tier, d.ReasonCode = capable, "multimodal_requires_capable_tier"

	return nil
}

func (d *Decision) applyCap(maxTier agents.Tier) {
	if tierIndex(d.Tier) > tierIndex(maxTier) {
		d.Tier, d.Capped, d.ReasonCode = maxTier, true, "capped_by_firm_max_tier"
	}
}

// recheckMultimodal re-verifies multimodal support after capping.
func (d *Decision) recheckMultimodal(f Features, maxTier agents.Tier) *Blocked {
	if !f.HasAttachments || f.supportsMultimodal(d.Tier) {
		return nil
	}
	capable, ok := multimodalTierWithin(f, d.Tier, maxTier)
	if !ok {
		return blocked(MultimodalUnsupported)
	}
	if capable != d.RequestedTier && tierIndex(capable) < tierIndex(d.RequestedTier) {
		d.Capped = true
	}
	d.Tier, d.ReasonCode = capable, "multimodal_requires_capable_tier"

	return nil
}

// applyBudget degrades a read-only call to Fast once the monthly budget is spent, and refuses the rest.
func (d *Decision) applyBudget(f Features, settings FirmSettings, usage MonthlyUsage) *Blocked {
	if settings.MonthlyTokenBudget == nil || usage.TokensUsed < *settings.MonthlyTokenBudget {
		return nil
	}
	if !f.IsReadOnly || (f.HasAttachments && !f.supportsMultimodal(agents.TierFast)) {
		return blocked(BudgetExhausted)
	}
	d.Tier, d.Degraded, d.ReasonCode = agents.TierFast, true, "degraded_budget_exhausted"

	return nil
}
