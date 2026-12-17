package agents_test

import (
	"context"
	"encoding/json"
	"fmt"
	"strings"
	"sync"
	"testing"

	"github.com/luisfelipeluis49/actaz/services/agents"
)

// fakeTransport replays scripted responses and records every request.
type fakeTransport struct {
	mu        sync.Mutex
	responses []*agents.HTTPResponse
	requests  []agents.HTTPRequest
}

func (f *fakeTransport) Send(_ context.Context, request agents.HTTPRequest) (*agents.HTTPResponse, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.requests = append(f.requests, request)
	if len(f.responses) == 0 {
		return nil, agents.ErrTransportNetwork
	}
	next := f.responses[0]
	f.responses = f.responses[1:]

	return next, nil
}

func (f *fakeTransport) body(t *testing.T, index int) map[string]any {
	t.Helper()
	var body map[string]any
	if err := json.Unmarshal(f.requests[index].Body, &body); err != nil {
		t.Fatal(err)
	}

	return body
}

func response(status int, body string) *agents.HTTPResponse {
	return &agents.HTTPResponse{Status: status, Headers: map[string]string{}, Body: []byte(body)}
}

func newTransport(responses ...*agents.HTTPResponse) *fakeTransport {
	return &fakeTransport{responses: responses}
}

func provider(transport agents.Transport, fallbacks ...string) *agents.GeminiProvider {
	return agents.NewGeminiProvider("synthetic-key-for-test",
		[3]string{"fast-model-test", "balanced-model-test", "reasoning-model-test"}, fallbacks, "embedding-model-test", transport)
}

func userRequest(tier agents.Tier, text string) *agents.CompletionRequest {
	return &agents.CompletionRequest{
		Tier: tier, Turns: []agents.Turn{agents.MessageTurn(agents.RoleUser, text)},
		Tools: []agents.ToolDefinition{}, Options: agents.Options{},
	}
}

func file(uri, mime string) agents.Part {
	return agents.Part{Type: agents.PartFile, URI: uri, MimeType: mime}
}

func partsRequest(parts ...agents.Part) *agents.CompletionRequest {
	request := userRequest(agents.TierFast, "")
	request.Turns[0].Parts = parts

	return request
}

func path(t *testing.T, value any, keys ...any) any {
	t.Helper()
	for _, key := range keys {
		switch k := key.(type) {
		case string:
			value = value.(map[string]any)[k]
		case int:
			value = value.([]any)[k]
		}
	}

	return value
}

func mustKind(t *testing.T, err error, want agents.Kind) *agents.Error {
	t.Helper()
	typed, ok := err.(*agents.Error)
	if !ok || typed.Kind != want {
		t.Fatalf("error %v, want kind %s", err, want)
	}

	return typed
}

func TestGeminiEmbeddingMarksTheKeySensitiveAndUsesRetrievalOptions(t *testing.T) {
	t.Parallel()
	transport := newTransport(response(200, `{"embedding":{"values":[0.25,-0.5,1.0]}}`))
	gemini := agents.NewGeminiProvider("synthetic-key-for-test", [3]string{"f", "b", "r"}, nil, "embedding-model-test", transport)
	embedding, err := gemini.Embed(context.Background(), &agents.EmbeddingRequest{Text: "test text", Purpose: agents.PurposeQuery, OutputDimensions: 3})
	if err != nil || embedding.Model != "embedding-model-test" || fmt.Sprint(embedding.Values) != "[0.25 -0.5 1]" {
		t.Fatalf("embedding %+v, %v", embedding, err)
	}
	assertKeyIsSensitive(t, transport.requests[0])
	body := transport.body(t, 0)
	if body["taskType"] != "RETRIEVAL_QUERY" || body["outputDimensionality"] != float64(3) {
		t.Fatalf("body %v", body)
	}
}

const fileAnswer = `{"id":"file-content-1","model":"fast-model-test","status":"completed",` +
	`"steps":[{"type":"model_output","content":[{"type":"text","text":"ok"}]}]}`

const wantFileContent = `[{"mime_type":"application/pdf","type":"document","uri":"gs://bucket/report.pdf"},` +
	`{"mime_type":"image/jpeg","type":"image","uri":"gs://bucket/photo.jpg"},` +
	`{"mime_type":"audio/mp3","type":"audio","uri":"gs://bucket/recording.mp3"},` +
	`{"mime_type":"video/mp4","type":"video","uri":"https://generativelanguage.googleapis.com/v1beta/files/testvideo0001"}]`

func assertKeyIsSensitive(t *testing.T, sent agents.HTTPRequest) {
	t.Helper()
	if sent.APIKey.Reveal() != "synthetic-key-for-test" || strings.Contains(sent.URL, "synthetic-key") {
		t.Fatalf("key handling: %s", sent.URL)
	}
	printed := fmt.Sprintf("%v %+v %#v", sent, sent, sent)
	if !strings.Contains(printed, "Sensitive") || strings.Contains(printed, "synthetic-key-for-test") {
		t.Fatalf("the key must print as Sensitive: %s", printed)
	}
}

func TestGeminiFilePartsUseInteractionsContentTypesAndRejectUnsupportedMime(t *testing.T) {
	t.Parallel()
	transport := newTransport(response(200, fileAnswer))
	_, err := provider(transport).Complete(context.Background(), partsRequest(
		file("gs://bucket/report.pdf", "application/pdf"), file("gs://bucket/photo.jpg", "image/jpeg"),
		file("gs://bucket/recording.mp3", "audio/mp3"), file("https://generativelanguage.googleapis.com/v1beta/files/testvideo0001", "video/mp4")))
	if err != nil {
		t.Fatal(err)
	}
	content, _ := json.Marshal(path(t, transport.body(t, 0), "input", 0, "content"))
	if string(content) != wantFileContent {
		t.Fatalf("content %s", content)
	}
	idle := newTransport()
	_, err = provider(idle).Complete(context.Background(), partsRequest(file("gs://bucket/archive.zip", "application/zip")))
	_ = mustKind(t, err, agents.ErrUnsupportedContent)
	if len(idle.requests) != 0 {
		t.Fatal("an unsupported part must not reach the transport")
	}
}

const firstStep = `{"id":"interaction-1","model":"reasoning-model-test","status":"requires_action","steps":[` +
	`{"type":"thought","signature":"opaque-thought-signature"},` +
	`{"type":"function_call","id":"call-1","name":"find_contact","arguments":{"email":"anon@example.test"}}],` +
	`"usage":{"total_input_tokens":12,"total_output_tokens":4,"total_thought_tokens":3,"total_tokens":19}}`

const secondStep = `{"id":"interaction-2","model":"reasoning-model-test","status":"completed",` +
	`"steps":[{"type":"model_output","content":[{"type":"text","text":"Contato localizado."}]}],` +
	`"usage":{"total_input_tokens":18,"total_output_tokens":5,"total_tokens":23}}`

var findContact = agents.ToolDefinition{
	Name: "find_contact", Description: "Find a contact by email",
	Parameters: json.RawMessage(`{"type":"object","properties":{"email":{"type":"string"}}}`),
}

func roundTripFollowUp(first *agents.Completion, original agents.Turn) *agents.CompletionRequest {
	return &agents.CompletionRequest{Tier: agents.TierFast, Tools: []agents.ToolDefinition{findContact}, Turns: []agents.Turn{
		original,
		{Kind: agents.TurnAssistantCall, Content: first.Content, Calls: first.ToolCalls, Continuation: first.Continuation},
		{Kind: agents.TurnToolResult, CallID: "call-1", Name: "find_contact", Result: json.RawMessage(`{"contact_id":7}`)},
	}}
}

func TestGeminiToolCallsRoundTripWithCallIdAndOpaqueContinuation(t *testing.T) {
	t.Parallel()
	transport := newTransport(response(200, firstStep), response(200, secondStep))
	gemini := provider(transport)
	original := agents.MessageTurn(agents.RoleUser, "Find this contact")
	first, err := gemini.Complete(context.Background(), &agents.CompletionRequest{
		Tier: agents.TierReasoning, Turns: []agents.Turn{original}, Tools: []agents.ToolDefinition{findContact},
	})
	assertFirstStep(t, first, err)
	second, err := gemini.Complete(context.Background(), roundTripFollowUp(first, original))
	if err != nil || second.Content != "Contato localizado." || *second.RequestID != "interaction-2" || *second.FinishReason != "completed" {
		t.Fatalf("second %+v, %v", second, err)
	}
	assertRoundTripBodies(t, transport)
}

func assertFirstStep(t *testing.T, first *agents.Completion, err error) {
	t.Helper()
	if err != nil || first.Model != "reasoning-model-test" || *first.FinishReason != "requires_action" ||
		*first.RequestID != "interaction-1" || *first.Usage.TotalTokens != 19 || first.ToolCalls[0].ID != "call-1" {
		t.Fatalf("first %+v, %v", first, err)
	}
}

func assertRoundTripBodies(t *testing.T, transport *fakeTransport) {
	t.Helper()
	if len(transport.requests) != 2 || path(t, transport.body(t, 0), "model") != "reasoning-model-test" ||
		path(t, transport.body(t, 0), "generation_config", "thinking_level") != "high" ||
		path(t, transport.body(t, 1), "model") != "reasoning-model-test" {
		t.Fatalf("requests %d: continuations stay on the issuing model", len(transport.requests))
	}
	input := path(t, transport.body(t, 1), "input")
	if path(t, input, 1, "signature") != "opaque-thought-signature" || path(t, input, 2, "id") != "call-1" ||
		path(t, input, 3, "call_id") != "call-1" || path(t, input, 3, "name") != "find_contact" {
		t.Fatalf("input %v", input)
	}
}

func TestGeminiRejectsMalformedToolCallBatches(t *testing.T) {
	t.Parallel()
	body := `{"steps":[{"type":"function_call","name":"missing_id","arguments":{}},{"type":"model_output","content":[{"type":"text","text":"ignored"}]}]}`
	_, err := provider(newTransport(response(200, body))).Complete(context.Background(), userRequest(agents.TierFast, "call tool"))
	_ = mustKind(t, err, agents.ErrInvalidResponse)
}

func TestGeminiRejectsDuplicateAndUndeclaredToolCalls(t *testing.T) {
	t.Parallel()
	declared := agents.ToolDefinition{Name: "lookup", Description: "Lookup a record", Parameters: json.RawMessage(`{"type":"object"}`)}
	for _, calls := range []string{
		`[{"type":"function_call","id":"duplicate","name":"lookup","arguments":{}},{"type":"function_call","id":"duplicate","name":"lookup","arguments":{}}]`,
		`[{"type":"function_call","id":"unknown","name":"undeclared","arguments":{}}]`,
	} {
		request := userRequest(agents.TierFast, "call tool")
		request.Tools = []agents.ToolDefinition{declared}
		_, err := provider(newTransport(response(200, `{"steps":`+calls+`}`))).Complete(context.Background(), request)
		_ = mustKind(t, err, agents.ErrInvalidToolCalls)
	}
}

func TestGeminiAuthErrorsStopFallbackAndEmbeddingErrorsAreTyped(t *testing.T) {
	t.Parallel()
	transport := newTransport(response(401, `{"error":"not logged"}`))
	_, err := provider(transport, "fallback-model-test").Complete(context.Background(), userRequest(agents.TierFast, "hello"))
	_ = mustKind(t, err, agents.ErrAuthentication)
	if len(transport.requests) != 1 {
		t.Fatalf("%d requests", len(transport.requests))
	}
	limited := &agents.HTTPResponse{Status: 429, Headers: map[string]string{"retry-after": "17"}, Body: []byte("{}")}
	embedTransport := newTransport(limited)
	query := agents.QueryEmbedding("text")
	_, err = provider(embedTransport, "fallback-model-test").Embed(context.Background(), &query)
	if typed := mustKind(t, err, agents.ErrRateLimited); typed.RetryAfterSecs == nil || *typed.RetryAfterSecs != 17 {
		t.Fatalf("retry hint %v", typed.RetryAfterSecs)
	}
	if len(embedTransport.requests) != 1 {
		t.Fatal("an embedding call never falls back")
	}
}

func TestGeminiModelMissingFallsBackButBillingAndQuotaFailClosed(t *testing.T) {
	t.Parallel()
	missing := response(404, `{"error":{"code":"model_not_found","status":"NOT_FOUND","message":"not found"}}`)
	fallback := response(200, `{"model":"fallback-model-test","status":"completed","steps":[{"type":"model_output","content":"ok"}]}`)
	transport := newTransport(missing, fallback)
	out, err := provider(transport, "fallback-model-test").Complete(context.Background(), userRequest(agents.TierFast, "hello"))
	if err != nil || out.Model != "fallback-model-test" || len(transport.requests) != 2 {
		t.Fatalf("fallback %+v, %v, %d requests", out, err, len(transport.requests))
	}
	billing := response(402, `{"error":{"code":402,"status":"PAYMENT_REQUIRED"}}`)
	quota := response(429, `{"error":{"code":429,"status":"RESOURCE_EXHAUSTED","details":[{"retryDelay":"23s"}]}}`)
	assertFailsClosed(t, billing, agents.ErrBillingRequired, nil)
	retry := uint64(23)
	assertFailsClosed(t, quota, agents.ErrQuotaExhausted, &retry)
}

func assertFailsClosed(t *testing.T, failure *agents.HTTPResponse, kind agents.Kind, retry *uint64) {
	t.Helper()
	transport := newTransport(failure)
	_, err := provider(transport, "fallback-model-test").Complete(context.Background(), userRequest(agents.TierFast, "hello"))
	typed := mustKind(t, err, kind)
	if len(transport.requests) != 1 || (retry != nil && (typed.RetryAfterSecs == nil || *typed.RetryAfterSecs != *retry)) {
		t.Fatalf("%s: %d requests, retry %v", kind, len(transport.requests), typed.RetryAfterSecs)
	}
	embedTransport := newTransport(failure)
	query := agents.QueryEmbedding("text")
	_, err = provider(embedTransport).Embed(context.Background(), &query)
	_ = mustKind(t, err, kind)
	if len(embedTransport.requests) != 1 {
		t.Fatal("an embedding failure never retries")
	}
}

func TestReasoningRouteAndStructuredOutputOptionsAreSent(t *testing.T) {
	t.Parallel()
	transport := newTransport(response(200, `{"model":"reasoning-model-test","status":"completed","steps":[{"type":"model_output","content":"{}"}]}`))
	request := userRequest(agents.TierReasoning, "return JSON")
	request.Turns[0].Parts = []agents.Part{{Type: agents.PartText, Text: "return JSON"}}
	maxTokens, temperature, mime := uint32(77), float32(0.2), "application/json"
	request.Options = agents.Options{MaxOutputTokens: &maxTokens, Temperature: &temperature, ResponseMimeType: &mime, ResponseSchema: json.RawMessage(`{"type":"object"}`)}
	if _, err := provider(transport).Complete(context.Background(), request); err != nil {
		t.Fatal(err)
	}
	body := transport.body(t, 0)
	if path(t, body, "generation_config", "thinking_level") != "high" || path(t, body, "generation_config", "max_output_tokens") != float64(77) ||
		path(t, body, "generation_config", "temperature") != 0.2 || path(t, body, "response_format", "mime_type") != "application/json" ||
		path(t, body, "response_format", "schema", "type") != "object" {
		t.Fatalf("body %v", body)
	}
}

func TestFakeProviderRemainsDeterministicAndOffline(t *testing.T) {
	t.Parallel()
	completion, err := agents.Fake{}.Complete(context.Background(), userRequest(agents.TierFast, "hello"))
	if err != nil || completion.Model != "fake-fast-v1" || completion.Content != "[fake:fake-fast-v1] hello" {
		t.Fatalf("completion %+v, %v", completion, err)
	}
	embedding, err := agents.Fake{}.Embed(context.Background(), &agents.EmbeddingRequest{Text: "hello", Purpose: agents.PurposeDocument, OutputDimensions: 3})
	if err != nil || embedding.Model != "fake-embedding-v1" || fmt.Sprint(embedding.Values) != "[5 1 0]" {
		t.Fatalf("embedding %+v, %v", embedding, err)
	}
}

func TestGeminiWithoutAKeyReportsNotConfiguredWithoutNetworkAccess(t *testing.T) {
	t.Parallel()
	transport := newTransport()
	gemini := agents.NewGeminiProvider(" ", [3]string{"f", "b", "r"}, nil, "embedding-model-test", transport)
	_, err := gemini.Complete(context.Background(), userRequest(agents.TierFast, "hello"))
	_ = mustKind(t, err, agents.ErrNotConfigured)
	query := agents.QueryEmbedding("hello")
	_, err = gemini.Embed(context.Background(), &query)
	_ = mustKind(t, err, agents.ErrNotConfigured)
	if len(transport.requests) != 0 {
		t.Fatal("a blank key must not reach the transport")
	}
}

func TestGeminiSerializesInlineDocumentAudioAndRejectsOversizedInlinePayload(t *testing.T) {
	t.Parallel()
	transport := newTransport(response(200, `{"id":"int-mm","model":"fast-model-test","status":"completed","steps":[{"type":"model_output","content":[{"type":"text","text":"Resumo"}]}]}`))
	gemini := agents.NewGeminiProvider("synthetic-key", [3]string{"f", "b", "r"}, nil, "embedding-model-test", transport)
	request := partsRequest(agents.Part{Type: agents.PartText, Text: "Analise"},
		agents.Part{Type: agents.PartDocument, MimeType: "application/pdf", Data: "JVBERi0="},
		agents.Part{Type: agents.PartAudio, MimeType: "audio/webm", Data: "GkXfoQ=="})
	completion, err := gemini.Complete(context.Background(), request)
	if err != nil || completion.Content != "Resumo" {
		t.Fatalf("completion %+v, %v", completion, err)
	}
	content := path(t, transport.body(t, 0), "input", 0, "content")
	if path(t, content, 1, "type") != "document" || path(t, content, 1, "data") != "JVBERi0=" ||
		path(t, content, 2, "type") != "audio" || path(t, content, 2, "mime_type") != "audio/webm" {
		t.Fatalf("content %v", content)
	}
	assertOversizedRejected(t, gemini, transport)
}

func assertOversizedRejected(t *testing.T, gemini *agents.GeminiProvider, transport *fakeTransport) {
	t.Helper()
	huge := partsRequest(agents.Part{Type: agents.PartDocument, MimeType: "application/pdf", Data: strings.Repeat("A", agents.MaxInlineDataBytes+1)})
	_, err := gemini.Complete(context.Background(), huge)
	_ = mustKind(t, err, agents.ErrRequestInvalid)
	if len(transport.requests) != 1 {
		t.Fatal("an oversized payload must not reach the transport")
	}
}

func TestGeminiTemperatureSerialisesAsShortestDecimal(t *testing.T) {
	t.Parallel()
	transport := newTransport(response(200, `{"model":"m","status":"completed","steps":[{"type":"model_output","content":"ok"}]}`))
	request := userRequest(agents.TierReasoning, "hi")
	temperature := float32(0.2)
	request.Options.Temperature = &temperature
	if _, err := provider(transport).Complete(context.Background(), request); err != nil {
		t.Fatal(err)
	}
	wire := string(transport.requests[0].Body)
	if !strings.Contains(wire, `"temperature":0.2`) || strings.Contains(wire, "0.20000000298") {
		t.Fatalf("wire %s", wire)
	}
}
