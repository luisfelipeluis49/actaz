package agentbridge_test

import (
	"context"
	"encoding/json"
	"fmt"
	"strings"
	"sync"
	"testing"

	"github.com/luisfelipeluis49/actaz/services/agentbridge"
	"github.com/luisfelipeluis49/actaz/services/agentrouting"
	"github.com/luisfelipeluis49/actaz/services/agents"
	"github.com/luisfelipeluis49/actaz/services/piiredaction"
	"github.com/luisfelipeluis49/actaz/support/siteassistant"
)

const (
	cpf   = "526.018.159-06"
	cnpj  = "93.786.579/7543-07"
	cnj   = "1017865-10.2023.8.26.0100"
	oab   = "OAB/SP 123.456"
	email = "joao.silva@exemplo.com.br"
	phone = "(11) 99987-6543"
)

var allIdentifiers = []string{cpf, cnpj, cnj, oab, email, phone}

func sentence() string {
	return fmt.Sprintf("CPF %s, CNPJ %s, processo %s, %s, e-mail %s, fone %s", cpf, cnpj, cnj, oab, email, phone)
}

// capture records exactly what a real provider would receive.
type capture struct {
	mu       sync.Mutex
	requests []*agents.CompletionRequest
	script   []string
}

func (c *capture) Complete(_ context.Context, request *agents.CompletionRequest) (*agents.Completion, error) {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.requests = append(c.requests, request)
	content := `{"ok":true}`
	if len(c.script) > 0 {
		content, c.script = c.script[0], c.script[1:]
	}

	return &agents.Completion{Content: content, Provider: "fake", Model: "fake-balanced-v1", ToolCalls: []agents.ToolCall{}, Citations: []string{}}, nil
}

func (c *capture) Embed(context.Context, *agents.EmbeddingRequest) (*agents.Embedding, error) {
	return &agents.Embedding{Model: "fake", Values: []float32{0}}, nil
}

func (c *capture) everythingSent(t *testing.T) string {
	t.Helper()
	encoded, err := json.Marshal(c.requests)
	if err != nil {
		t.Fatal(err)
	}

	return string(encoded)
}

func assertRedacted(t *testing.T, c *capture) {
	t.Helper()
	sent := c.everythingSent(t)
	for _, value := range allIdentifiers {
		if strings.Contains(sent, value) {
			t.Fatalf("%s reached the provider", value)
		}
	}
	if !strings.Contains(sent, "[CPF_1]") {
		t.Fatal("the placeholder, not the value, was sent")
	}
}

func TestRoutingClassifierSeesOnlyPlaceholders(t *testing.T) {
	t.Parallel()
	c := &capture{}
	_, failure := agentrouting.Classify(context.Background(), piiredaction.Wrap(c), sentence(), false, agentrouting.DefaultSettings(), agentrouting.MonthlyUsage{})
	if failure != nil || len(c.requests) != 1 {
		t.Fatalf("classifier call: %v, %d requests", failure, len(c.requests))
	}
	assertRedacted(t, c)
}

func TestWebsiteAssistantRedactsQuestionAndHistoryAndRestoresTheReply(t *testing.T) {
	t.Parallel()
	c := &capture{script: []string{"Anotei [CPF_1], obrigado."}}
	assistant := agentbridge.SiteAssistant{Provider: piiredaction.Wrap(c)}
	history := []siteassistant.Turn{{FromVisitor: true, Content: "Meu CPF é " + cpf}}
	reply, err := assistant.Complete(context.Background(), "Você é o assistente.", history, sentence())
	if err != nil {
		t.Fatal(err)
	}
	assertRedacted(t, c)
	if reply.Content != "Anotei "+cpf+", obrigado." {
		t.Fatalf("reply %q", reply.Content)
	}
}
