package agentbridge

import (
	"context"
	"encoding/json"

	"github.com/luisfelipeluis49/actaz/services/agents"
	"github.com/luisfelipeluis49/actaz/support/docvalidation/provider"
)

// DocumentValidator completes multimodal document checks through an agents.Provider.
type DocumentValidator struct{ Provider agents.Provider }

// validationSchema is the structured output of the document check.
const validationSchema = `{"type":"object","properties":{` +
	`"detected_kind":{"type":"string","enum":["rg_cnh","cpf","comprovante_residencia","procuracao","contrato_social","certidao","comprovante_renda","outro","indeterminado"]},` +
	`"legibility":{"type":"string","enum":["ok","poor","unreadable","indeterminado"]},` +
	`"detected_issue_date":{"type":["string","null"],"description":"YYYY-MM-DD ou null"},` +
	`"detected_expiry_date":{"type":["string","null"],"description":"YYYY-MM-DD ou null"},` +
	`"holder_name_matches":{"type":"string","enum":["match","mismatch","indeterminado"]},` +
	`"completeness":{"type":"string","enum":["complete","incomplete","indeterminado"]},` +
	`"confidence":{"type":"string","enum":["high","medium","low","indeterminado"]},` +
	`"issues":{"type":"array","items":{"type":"string"}},"summary":{"type":"string"}},` +
	`"required":["detected_kind","legibility","detected_issue_date","detected_expiry_date","holder_name_matches","completeness","confidence","issues","summary"]}`

// Complete sends the check and maps the answer back.
func (v DocumentValidator) Complete(ctx context.Context, req provider.CompletionRequest) (provider.Completion, error) {
	completion, err := v.Provider.Complete(ctx, agentRequest(req))
	if err != nil {
		return provider.Completion{}, err
	}

	return validatorCompletion(completion), nil
}

func agentRequest(req provider.CompletionRequest) *agents.CompletionRequest {
	turns := make([]agents.Turn, len(req.Messages))
	for i, message := range req.Messages {
		turns[i] = agents.Turn{Kind: agents.TurnMessage, Role: agents.Role(message.Role), Content: message.Content, Parts: agentParts(message.Parts)}
	}
	temperature, maxTokens, mime := float32(req.Temperature), uint32(req.MaxOutputTokens), "application/json"
	options := agents.Options{Temperature: &temperature, MaxOutputTokens: &maxTokens}
	if req.ResponseJSONSchema {
		options.ResponseMimeType, options.ResponseSchema = &mime, json.RawMessage(validationSchema)
	}

	return &agents.CompletionRequest{Tier: agents.Tier(req.Tier), Turns: turns, Tools: []agents.ToolDefinition{}, Options: options}
}

func agentParts(parts []provider.ContentPart) []agents.Part {
	out := make([]agents.Part, len(parts))
	for i, part := range parts {
		out[i] = agents.Part{Type: part.Kind, Text: part.Text, MimeType: part.MimeType, Data: part.Data}
	}

	return out
}

func validatorCompletion(c *agents.Completion) provider.Completion {
	out := provider.Completion{Content: c.Content, Provider: c.Provider, Model: c.Model, FinishReason: c.FinishReason, RequestID: c.RequestID}
	if c.Usage != nil {
		out.Usage = &provider.TokenUsage{
			InputTokens: signed(c.Usage.InputTokens), OutputTokens: signed(c.Usage.OutputTokens),
			ThoughtTokens: signed(c.Usage.ThoughtTokens), TotalTokens: signed(c.Usage.TotalTokens),
		}
	}

	return out
}

func signed(value *uint64) *int64 {
	if value == nil {
		return nil
	}
	converted := int64(*value)

	return &converted
}
