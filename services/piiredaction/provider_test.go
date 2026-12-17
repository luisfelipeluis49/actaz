package piiredaction_test

import (
	"context"
	"encoding/json"
	"strings"
	"sync"
	"testing"

	"github.com/luisfelipeluis49/actaz/services/agents"
	"github.com/luisfelipeluis49/actaz/services/piiredaction"
)

// capture records what the gate lets through and replies with a scripted answer.
type capture struct {
	mu       sync.Mutex
	requests []*agents.CompletionRequest
	embeds   []string
	reply    *agents.Completion
}

func replying(content string, calls ...agents.ToolCall) *capture {
	return &capture{reply: &agents.Completion{
		Content: content, Provider: "fake", Model: "fake", ToolCalls: calls, Citations: []string{},
	}}
}

func (c *capture) Complete(_ context.Context, request *agents.CompletionRequest) (*agents.Completion, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.requests = append(c.requests, request)
	if c.reply == nil {
		return nil, agents.New(agents.ErrInvalidResponse)
	}
	copied := *c.reply

	return &copied, nil
}

func (c *capture) Embed(_ context.Context, request *agents.EmbeddingRequest) (*agents.Embedding, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.embeds = append(c.embeds, request.Text)

	return &agents.Embedding{Model: "fake", Values: []float32{0, 0, 0, 0}}, nil
}

func (c *capture) sent(t *testing.T, index int) string {
	t.Helper()
	encoded, err := json.Marshal(c.requests[index].Turns)
	if err != nil {
		t.Fatal(err)
	}

	return string(encoded)
}

func request(options agents.Options, turns ...agents.Turn) *agents.CompletionRequest {
	return &agents.CompletionRequest{Tier: agents.TierFast, Turns: turns, Tools: []agents.ToolDefinition{}, Options: options}
}

func user(text string) agents.Turn { return agents.MessageTurn(agents.RoleUser, text) }

func complete(t *testing.T, c *capture, options agents.Options, turns ...agents.Turn) *agents.Completion {
	t.Helper()
	out, err := piiredaction.Wrap(c).Complete(context.Background(), request(options, turns...))
	if err != nil {
		t.Fatal(err)
	}

	return out
}

const caseText = "Processo 1017865-10.2023.8.26.0100"

func cnjCall() agents.ToolCall {
	return agents.ToolCall{ID: "c1", Name: "get_case", Arguments: json.RawMessage(`{"case_number":"[CNJ_1]","n":3}`)}
}

func continuation() *agents.Continuation {
	return &agents.Continuation{Provider: "gemini", Model: "m", Opaque: []json.RawMessage{json.RawMessage(`{"sig":"[CNJ_1]"}`)}}
}

func followUpTurns(calls ...agents.ToolCall) []agents.Turn {
	return []agents.Turn{
		user(caseText),
		{Kind: agents.TurnAssistantCall, Calls: calls, Continuation: continuation()},
		{Kind: agents.TurnToolResult, CallID: "c1", Name: "get_case", Result: json.RawMessage(`{"cliente":{"cpf":"526.018.159-06"}}`)},
	}
}

func TestTheInnerProviderSeesPlaceholdersAndTheCallerGetsRealValuesBack(t *testing.T) {
	t.Parallel()
	c := replying("Contatar [CPF_1] por [EMAIL_1] ([CPF_7] é invenção).")
	out := complete(t, c, agents.Options{}, user("Cliente CPF 526.018.159-06, e-mail joao.silva@exemplo.com.br"))
	sent := c.sent(t, 0)
	if !strings.Contains(sent, "[CPF_1]") || !strings.Contains(sent, "[EMAIL_1]") {
		t.Fatalf("placeholders missing: %s", sent)
	}
	if strings.Contains(sent, "526.018.159-06") || strings.Contains(sent, "joao.silva") {
		t.Fatalf("real values leaked: %s", sent)
	}
	if want := "Contatar 526.018.159-06 por joao.silva@exemplo.com.br ([CPF_7] é invenção)."; out.Content != want {
		t.Fatalf("content %q", out.Content)
	}
}

func TestToolCallArgumentsAreRestoredBeforeToolsRun(t *testing.T) {
	t.Parallel()
	out := complete(t, replying("", cnjCall()), agents.Options{}, user(caseText))
	if got := string(out.ToolCalls[0].Arguments); got != `{"case_number":"1017865-10.2023.8.26.0100","n":3}` {
		t.Fatalf("arguments %s", got)
	}
}

func TestToolResultsReachTheNextCallRedacted(t *testing.T) {
	t.Parallel()
	c := replying("", cnjCall())
	first := complete(t, c, agents.Options{}, user(caseText))
	complete(t, c, agents.Options{}, followUpTurns(first.ToolCalls...)...)
	sent := c.sent(t, 1)
	if strings.Contains(sent, "526.018.159-06") || strings.Contains(sent, "1017865-10") {
		t.Fatalf("real values leaked: %s", sent)
	}
	if !strings.Contains(sent, `"cpf":"[CPF_1]"`) || !strings.Contains(sent, `"case_number":"[CNJ_1]"`) {
		t.Fatalf("placeholders missing: %s", sent)
	}
}

func TestGeminiContinuationDataPassesByteForByte(t *testing.T) {
	t.Parallel()
	c := replying("", cnjCall())
	complete(t, c, agents.Options{}, followUpTurns(cnjCall())...)
	got, _ := json.Marshal(c.requests[0].Turns[1].Continuation)
	want, _ := json.Marshal(continuation())
	if string(got) != string(want) {
		t.Fatalf("continuation changed: %s", got)
	}
}

func TestJSONOutputStaysValidAfterRestore(t *testing.T) {
	t.Parallel()
	plan := `{"objetivo":"Falar com [EMAIL_1] sobre [CNJ_1] e \"citar\" [LIT_1]","passos":["[CPF_1]"]}`
	mime := "application/json"
	text := "x [CPF_1] joao@ex.com 1017865-10.2023.8.26.0100 CPF 526.018.159-06"
	out := complete(t, replying(plan), agents.Options{ResponseMimeType: &mime}, user(text))
	var parsed struct {
		Objetivo string   `json:"objetivo"`
		Passos   []string `json:"passos"`
	}
	if err := json.Unmarshal([]byte(out.Content), &parsed); err != nil {
		t.Fatalf("invalid JSON: %v: %s", err, out.Content)
	}
	if parsed.Passos[0] != "526.018.159-06" || !strings.Contains(parsed.Objetivo, "joao@ex.com") {
		t.Fatalf("parsed %+v", parsed)
	}
}

func TestMediaPartsPassThroughAndTextPartsAreRedacted(t *testing.T) {
	t.Parallel()
	c := replying("ok")
	message := agents.Turn{Kind: agents.TurnMessage, Role: agents.RoleUser, Content: "CPF 526.018.159-06", Parts: []agents.Part{
		{Type: agents.PartText, Text: "fone (11) 99987-6543"},
		{Type: agents.PartImage, MimeType: "image/png", Data: "AAAA"},
	}}
	complete(t, c, agents.Options{}, message)
	sent := c.sent(t, 0)
	if strings.Contains(sent, "99987") || strings.Contains(sent, "526.018") || !strings.Contains(sent, "AAAA") {
		t.Fatalf("sent %s", sent)
	}
}

func TestEmbeddingsAreRedactedOneWayForDocumentsAndQueries(t *testing.T) {
	t.Parallel()
	c := replying("")
	provider := piiredaction.Wrap(c)
	for _, request := range []agents.EmbeddingRequest{
		agents.DocumentEmbedding("Cliente 526.018.159-06 contratou"), agents.QueryEmbedding("quem é 526.018.159-06?"),
	} {
		if _, err := provider.Embed(context.Background(), &request); err != nil {
			t.Fatal(err)
		}
	}
	if len(c.embeds) != 2 || c.embeds[0] != "Cliente [CPF_1] contratou" || c.embeds[1] != "quem é [CPF_1]?" {
		t.Fatalf("embeds %v", c.embeds)
	}
}

func TestProviderErrorsPassThrough(t *testing.T) {
	t.Parallel()
	_, err := piiredaction.Wrap(&capture{}).Complete(context.Background(), request(agents.Options{}, user("oi")))
	if agents.KindOf(err) != agents.ErrInvalidResponse {
		t.Fatalf("error %v", err)
	}
}
