package docvalidation

import (
	"context"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/agentrouting"
	"github.com/luisfelipeluis49/actaz/services/agents"
)

const msgProviderFailed = "Falha ao consultar o provedor de IA para validação do documento."

// completeRouted routes the call under the firm's limits, runs it and records
// its tokens. A non-empty failure is the pt-BR reason the check could not run.
func completeRouted(ctx context.Context, provider Provider, req *models.DocumentRequirement, request CompletionRequest) (Completion, string, error) {
	inputChars := 0
	for _, message := range request.Messages {
		for _, part := range message.Parts {
			inputChars += len(part.Data)
		}
	}
	decision, refusal, err := routeValidation(ctx, req.FirmID, inputChars)
	if err != nil || refusal != nil {
		return Completion{}, refusalMessage(refusal), err
	}
	request.Tier = string(decision.Tier)
	completion, err := provider.Complete(ctx, request)
	if err != nil {
		return Completion{}, msgProviderFailed, nil
	}

	return completion, "", recordUsage(ctx, req.FirmID, decision.Tier, completion)
}

func refusalMessage(refusal *agentrouting.Blocked) string {
	if refusal == nil {
		return ""
	}

	return refusal.MessagePT()
}

// routeValidation picks the model tier under the firm's AI limits and monthly
// budget, exactly as every other LLM call of the ERP does.
func routeValidation(ctx context.Context, firmID int64, inputChars int) (agentrouting.Decision, *agentrouting.Blocked, error) {
	settings := agentrouting.DefaultSettings()
	if firm, err := model.Find[models.Firm](ctx, firmID); err == nil {
		settings = agentrouting.SettingsFromFirm(&firm)
	}
	usage, err := agentrouting.LoadUsage(ctx, firmID)
	if err != nil {
		return agentrouting.Decision{}, nil, err
	}
	features := agentrouting.DefaultFeatures()
	features.EstimatedInputChars, features.HasAttachments = inputChars, true
	decision, refusal := agentrouting.Select(agentrouting.ValidacaoDocumento, features, settings, usage)

	return decision, refusal, nil
}

// recordUsage stores the call's tokens in the firm's monthly usage.
func recordUsage(ctx context.Context, firmID int64, tier agents.Tier, completion Completion) error {
	tokens := uint64(0)
	if completion.Usage != nil && completion.Usage.TotalTokens != nil && *completion.Usage.TotalTokens > 0 {
		tokens = uint64(*completion.Usage.TotalTokens)
	}
	usedModel := completion.Model

	return agentrouting.RecordUsageEvent(ctx, firmID, agentrouting.ValidacaoDocumento, tier, &usedModel, tokens)
}
