package siteintake

import (
	"strings"

	"go.laravel.com/web"

	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
)

const (
	maxMessage = "Use no máximo :max caracteres."
	msgPrivacy = "Confirme que leu o aviso de privacidade."
	msgEmail   = "Informe um e-mail válido."
)

// Consents are the fields every public form shares: the privacy
// acknowledgment, the purpose-specific opt-ins and their text version.
type Consents struct {
	PrivacyAcknowledged  bool   `json:"privacy_acknowledged"`
	ServiceSensitiveData bool   `json:"service_sensitive_data"`
	Newsletter           bool   `json:"newsletter"`
	ConsentTextVersion   string `json:"consent_text_version"`
}

func (c *Consents) rules() []validation.FieldRules {
	return []validation.FieldRules{
		rule.Field(&c.PrivacyAcknowledged, rule.Accepted.Message(msgPrivacy)),
		rule.Field(&c.ConsentTextVersion, rule.Max(32)),
	}
}

func required(message string, more ...validation.Rule) []validation.Rule {
	return append([]validation.Rule{rule.Required.Message(message)}, more...)
}

// ContactForm is POST /contato. Website is the honeypot: real visitors never
// see or fill it.
type ContactForm struct {
	PracticeArea string `json:"practice_area"`
	FirstName    string `json:"first_name"`
	LastName     string `json:"last_name"`
	Phone        string `json:"phone"`
	Email        string `json:"email"`
	Message      string `json:"message"`
	Website      string `json:"website"`
	Consents
}

// Authorize lets any visitor in: the Gate already closed the firm's intake.
func (ContactForm) Authorize(*web.Request) error { return nil }

// Rules validates every field with the pt-BR messages of the Rust app.
func (f *ContactForm) Rules() validation.Rules {
	return validation.For(f, append(f.rules(),
		rule.Field(&f.FirstName, required("Informe seu nome.", rule.Max(120).Message(maxMessage))...),
		rule.Field(&f.LastName, required("Informe seu sobrenome.", rule.Max(120).Message(maxMessage))...),
		rule.Field(&f.Phone, required("Informe seu telefone.", rule.Max(50).Message(maxMessage))...),
		rule.Field(&f.Email, required("Informe seu e-mail.", rule.Email.Message(msgEmail), rule.Max(255).Message(maxMessage))...),
		rule.Field(&f.Message, rule.Max(5000).Message(maxMessage)),
	)...)
}

// BookingForm is POST /agendamento.
type BookingForm struct {
	PracticeArea string `json:"practice_area"`
	Name         string `json:"name"`
	Email        string `json:"email"`
	Phone        string `json:"phone"`
	Area         string `json:"area"`
	Date         string `json:"date"`
	Time         string `json:"time"`
	Message      string `json:"message"`
	Website      string `json:"website"`
	Consents
}

// Authorize lets any visitor in.
func (BookingForm) Authorize(*web.Request) error { return nil }

// Rules validates every field with the pt-BR messages of the Rust app.
func (f *BookingForm) Rules() validation.Rules {
	return validation.For(f, append(f.rules(),
		rule.Field(&f.Name, required("Informe seu nome.", rule.Max(255).Message(maxMessage))...),
		rule.Field(&f.Email, required("Informe seu e-mail.", rule.Email.Message(msgEmail), rule.Max(255).Message(maxMessage))...),
		rule.Field(&f.Phone, required("Informe seu telefone.", rule.Max(50).Message(maxMessage))...),
		rule.Field(&f.Area, required("Escolha a área de atuação.", rule.Max(64).Message(maxMessage))...),
		rule.Field(&f.Date, required("Escolha a data.", rule.Date.Message("Informe uma data válida."))...),
		rule.Field(&f.Time, required("Escolha o horário.", rule.Max(5).Message(maxMessage))...),
		rule.Field(&f.Message, rule.Max(5000).Message(maxMessage)),
	)...)
}

// ChatbotLeadForm is POST /chatbot/leads.
type ChatbotLeadForm struct {
	Phone       string `json:"phone"`
	Name        string `json:"name"`
	Email       string `json:"email"`
	Subject     string `json:"subject"`
	Description string `json:"description"`
	Consents
}

// Authorize lets any visitor in.
func (ChatbotLeadForm) Authorize(*web.Request) error { return nil }

// Rules validates every field with the pt-BR messages of the Rust app.
func (f *ChatbotLeadForm) Rules() validation.Rules {
	return validation.For(f, append(f.rules(),
		rule.Field(&f.Phone, rule.Max(50)),
		rule.Field(&f.Name, required("Informe seu nome.", rule.Max(120).Message(maxMessage))...),
		rule.Field(&f.Email, required("Informe seu e-mail.", rule.Email.Message(msgEmail), rule.Max(255).Message(maxMessage))...),
		rule.Field(&f.Subject, required("Informe o assunto.", rule.Max(255).Message(maxMessage))...),
		rule.Field(&f.Description, required("Descreva sua solicitação.", rule.Max(5000).Message(maxMessage))...),
	)...)
}

// isBot is true when the honeypot holds anything but whitespace.
func isBot(honeypot string) bool { return strings.TrimSpace(honeypot) != "" }
