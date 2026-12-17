package agentbridge

import (
	"context"

	"github.com/luisfelipeluis49/actaz/services/agents"
	"github.com/luisfelipeluis49/actaz/support/siteassistant"
)

// SiteAssistant answers website visitors through an agents.Provider.
type SiteAssistant struct{ Provider agents.Provider }

// Complete asks the fast tier for a reply to question, given the latest history turns.
func (a SiteAssistant) Complete(ctx context.Context, system string, history []siteassistant.Turn, question string) (siteassistant.Completion, error) {
	turns := []agents.Turn{agents.MessageTurn(agents.RoleSystem, system)}
	start := max(len(history)-siteassistant.MaxHistory, 0)
	for _, turn := range history[start:] {
		role := agents.RoleAssistant
		if turn.FromVisitor {
			role = agents.RoleUser
		}
		turns = append(turns, agents.MessageTurn(role, turn.Content))
	}
	turns = append(turns, agents.MessageTurn(agents.RoleUser, question))

	completion, err := a.Provider.Complete(ctx, &agents.CompletionRequest{Tier: agents.TierFast, Turns: turns, Tools: []agents.ToolDefinition{}})
	if err != nil {
		return siteassistant.Completion{}, err
	}

	return siteCompletion(completion), nil
}

func siteCompletion(c *agents.Completion) siteassistant.Completion {
	out := siteassistant.Completion{Content: c.Content, Provider: c.Provider, Model: c.Model}
	if c.FinishReason != nil {
		out.FinishReason = *c.FinishReason
	}
	if c.RequestID != nil {
		out.RequestID = *c.RequestID
	}
	if c.Usage != nil {
		out.Usage = siteassistant.Usage{
			PromptTokens: count(c.Usage.InputTokens), CompletionTokens: count(c.Usage.OutputTokens), TotalTokens: count(c.Usage.TotalTokens),
		}
	}

	return out
}

func count(value *uint64) int {
	if value == nil {
		return 0
	}

	return int(*value)
}
