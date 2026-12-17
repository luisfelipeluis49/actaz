package feature_test

import (
	"context"
	"encoding/json"
	"strings"
	"sync"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/agentbridge"
	"github.com/luisfelipeluis49/actaz/services/agents"
	"github.com/luisfelipeluis49/actaz/services/piiredaction"
)

const piiCPF = "526.018.159-06"

// piiCapture records every request a real provider would receive.
type piiCapture struct {
	mu       sync.Mutex
	requests []*agents.CompletionRequest
}

func (c *piiCapture) Complete(_ context.Context, request *agents.CompletionRequest) (*agents.Completion, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.requests = append(c.requests, request)

	return &agents.Completion{Content: `{"ok":true}`, Provider: "fake", Model: "fake-fast-v1", ToolCalls: []agents.ToolCall{}, Citations: []string{}}, nil
}

func (c *piiCapture) Embed(context.Context, *agents.EmbeddingRequest) (*agents.Embedding, error) {
	return &agents.Embedding{Model: "fake", Values: []float32{0}}, nil
}

func (c *piiCapture) sent(t *testing.T) []byte {
	t.Helper()
	c.mu.Lock()
	defer c.mu.Unlock()
	encoded, err := json.Marshal(c.requests)
	if err != nil {
		t.Fatal(err)
	}

	return encoded
}

// validatedCapture runs a document check over a contact whose name holds a CPF and returns what the provider saw.
func validatedCapture(t *testing.T) *piiCapture {
	t.Helper()

	f := newDocValFixture(t, true, withValidationGemini())
	capture := &piiCapture{}
	services.From(f.firmA.Client.Context()).DocumentValidator = agentbridge.DocumentValidator{Provider: piiredaction.Wrap(capture)}
	contact := f.firmA.Contact(func(c *models.Contact) { c.Name = "Maria CPF " + piiCPF })
	legalCase := seedDocValCase(f.firmA, contact.ID)
	req := createDocReq(t, f.firmA, legalCase.ID, contact.ID, f.adminA.User.ID, "Comprovante", "comprovante_residencia", int32Ptr(90))
	doc := createCaseDoc(t, f.firmA, f.adminA, legalCase.ID, contact.ID, "Comprovante")
	validateReq(t, f.firmA, f.adminA, &req, &doc)

	return capture
}

func TestDocumentValidationRedactsTextParts(t *testing.T) {
	t.Parallel()

	capture := validatedCapture(t)
	sent := string(capture.sent(t))
	if len(capture.requests) == 0 {
		t.Fatal("the validation job reached no provider")
	}
	if strings.Contains(sent, piiCPF) || !strings.Contains(sent, "[CPF_1]") {
		t.Fatalf("the provider must see the placeholder, not the CPF: %s", sent)
	}
}

func TestDocumentValidationKeepsTheMedia(t *testing.T) {
	t.Parallel()

	capture := validatedCapture(t)
	if len(capture.requests) == 0 || !strings.Contains(string(capture.sent(t)), `"type":"document"`) {
		t.Fatal("the document part must pass through the gate")
	}
}
