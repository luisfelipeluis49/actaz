package siteintake

import (
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/siteassistant"
)

// ChatbotTurn is one earlier turn of the conversation, as the browser sent it.
type ChatbotTurn struct {
	Role    string `json:"role"`
	Content string `json:"content"`
}

// ChatbotMessageForm is POST /chatbot/messages.
type ChatbotMessageForm struct {
	Message string        `json:"message"`
	History []ChatbotTurn `json:"history"`
}

// Authorize lets any visitor in.
func (ChatbotMessageForm) Authorize(*web.Request) error { return nil }

// Rules rejects an empty question and a long conversation; each turn checks itself.
func (f *ChatbotMessageForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Message, rule.Required.Message("Escreva sua pergunta."), rule.Max(1000).Message(maxMessage)),
		rule.Field(&f.History, rule.Max(40).Message("A conversa ficou longa demais. Recomece a conversa.")),
	)
}

// Rules rejects a forged role (anything but user or assistant) and a long turn.
func (t *ChatbotTurn) Rules() validation.Rules {
	const invalid = "Mensagem inválida."

	return validation.For(t,
		rule.Field(&t.Role, rule.Required.Message(invalid), rule.In("user", "assistant").Message(invalid)),
		rule.Field(&t.Content, rule.Required.Message(invalid), rule.Max(2000).Message(maxMessage)),
	)
}

func notConfigured() *web.Response {
	return web.JSON(map[string]any{"unavailable": true, "reply": siteassistant.MsgNotConfigured}).WithStatus(503)
}

func unavailable() *web.Response {
	return web.JSON(map[string]any{"unavailable": true, "reply": siteassistant.MsgUnavailable}).WithStatus(503)
}

// ChatbotMessage is POST /chatbot/messages (ADR 0010): the assistant answers
// from the site's content and each exchange is logged by metadata only
// (AGENTS.md rule 6). Without the paid-service opt-in, the key or the firm's
// confirmed transfer basis it answers 503.
func ChatbotMessage(r *web.Request) *web.Response {
	firm := intakeFirm(r)
	if !siteassistant.EnabledFor(services.From(r).Settings.Gemini.IsConfigured(), firm) {
		return notConfigured()
	}

	form, err := r.Validate[ChatbotMessageForm]()
	if err != nil {
		return web.Fail(err)
	}

	provider := services.From(r).SiteAssistant
	if provider == nil {
		return notConfigured()
	}

	return reply(r, provider, firm, form)
}

func reply(r *web.Request, provider siteassistant.Provider, firm *models.Firm, form ChatbotMessageForm) *web.Response {
	history := make([]siteassistant.Turn, 0, len(form.History))
	for _, turn := range form.History {
		history = append(history, siteassistant.Turn{FromVisitor: turn.Role == "user", Content: turn.Content})
	}

	completion, err := provider.Complete(r, siteassistant.SystemPrompt(firm.FaqItems.V), history, form.Message)
	if err != nil {
		return unavailable()
	}

	if err := audit(r, firm.ID, completion); err != nil {
		return web.Fail(err)
	}

	return web.JSON(map[string]any{"reply": completion.Content})
}

// replyAudit is the metadata of a chatbot reply: never the text itself.
type replyAudit struct {
	Kind         string              `json:"kind"`
	Provider     string              `json:"provider"`
	Model        string              `json:"model"`
	FinishReason string              `json:"finish_reason"`
	Usage        siteassistant.Usage `json:"usage"`
	RequestID    string              `json:"request_id"`
}

// audit logs the exchange without its text: model, usage and request id only.
func audit(r *web.Request, firmID int64, completion siteassistant.Completion) error {
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &firmID, Action: "website_chatbot.reply",
		Metadata: replyAudit{
			Kind: "assistant_reply", Provider: completion.Provider, Model: completion.Model,
			FinishReason: completion.FinishReason, Usage: completion.Usage, RequestID: completion.RequestID,
		},
	})

	return err
}
