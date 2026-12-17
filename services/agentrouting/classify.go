package agentrouting

import (
	"context"
	"encoding/json"
	"strconv"
	"strings"
	"time"

	"github.com/luisfelipeluis49/actaz/services/agents"
)

// ClassifierOutcome is a successful classifier call.
type ClassifierOutcome struct {
	Complexity Complexity
	Decision   Decision
	Completion *agents.Completion
	LatencyMS  int64
}

// ClassifierFailure is a failed classifier call; the decision is still audited.
type ClassifierFailure struct {
	Decision  Decision
	LatencyMS int64
	Err       error
}

const classifierSystem = "Classifique a complexidade da solicitação jurídica apenas pelo texto do pedido. " +
	"Responda exclusivamente em JSON válido: {\"complexity\":\"simples\"|\"moderado\"|\"complexo\"}."

const classifierSchema = `{"type":"object","properties":{"complexity":{"type":"string","enum":["simples","moderado","complexo"]}},"required":["complexity"]}`

// Classify runs the optional Fast structured-output classifier on the user
// prompt text only (never case data or attachments).
func Classify(ctx context.Context, provider agents.Provider, prompt string, hasAttachments bool, settings FirmSettings, usage MonthlyUsage) (*ClassifierOutcome, *ClassifierFailure) {
	features := DefaultFeatures()
	features.EstimatedInputChars = len(prompt)
	decision, refused := Select(Classificador, features, settings, usage)
	if refused != nil {
		fallback := Decision{Tier: agents.TierFast, RequestedTier: agents.TierFast, ReasonCode: "default_classifier"}

		return nil, &ClassifierFailure{Decision: fallback, Err: agents.New(agents.ErrRequestInvalid)}
	}
	started := time.Now()
	completion, err := provider.Complete(ctx, classifierRequest(decision.Tier, prompt, hasAttachments))
	latency := time.Since(started).Milliseconds()
	if err != nil {
		return nil, &ClassifierFailure{Decision: decision, LatencyMS: latency, Err: err}
	}

	return &ClassifierOutcome{Complexity: parseComplexity(completion.Content), Decision: decision, Completion: completion, LatencyMS: latency}, nil
}

func classifierRequest(tier agents.Tier, prompt string, hasAttachments bool) *agents.CompletionRequest {
	user := "Solicitação (anexos=" + strconv.FormatBool(hasAttachments) + ", tamanho=" + strconv.Itoa(len(prompt)) + "): " + prompt
	maxTokens, mime := uint32(64), "application/json"

	return &agents.CompletionRequest{
		Tier: tier,
		Turns: []agents.Turn{
			agents.MessageTurn(agents.RoleSystem, classifierSystem), agents.MessageTurn(agents.RoleUser, user),
		},
		Tools:   []agents.ToolDefinition{},
		Options: agents.Options{MaxOutputTokens: &maxTokens, ResponseMimeType: &mime, ResponseSchema: json.RawMessage(classifierSchema)},
	}
}

// parseComplexity reads {"complexity": ...}; anything unusable is Moderado.
func parseComplexity(content string) Complexity {
	var raw struct {
		Complexity *string `json:"complexity"`
	}
	if json.Unmarshal([]byte(strings.TrimSpace(content)), &raw) != nil || raw.Complexity == nil {
		return Moderado
	}
	switch strings.TrimSpace(*raw.Complexity) {
	case "simples":
		return Simples
	case "complexo":
		return Complexo
	}

	return Moderado
}
