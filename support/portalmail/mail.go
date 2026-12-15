// Package portalmail defines the client-portal mail types and Mailer interface
// so services.Services can hold the mailer without an import cycle.
package portalmail

import (
	"context"
	"fmt"

	"go.laravel.com/mail"
)

// LoginCodeMail carries the magic link and 6-digit OTP sent to a portal client.
type LoginCodeMail struct {
	To          string
	FirmName    string
	ContactName string
	MagicURL    string
	OTPCode     string
	TTLMinutes  int64
}

// Build renders the plain-text login email.
func (m LoginCodeMail) Build() mail.Message {
	body := fmt.Sprintf(
		"Olá, %s.\n\nUse o link abaixo ou o código de uso único para acessar o Portal do Cliente de %s:\n\n"+
			"Link de acesso: %s\nCódigo de acesso: %s\n\nEste acesso expira em %d minutos e pode ser usado apenas uma vez.\n"+
			"Se você não solicitou este acesso, ignore esta mensagem.",
		m.ContactName, m.FirmName, m.MagicURL, m.OTPCode, m.TTLMinutes,
	)
	return mail.Message{Subject: "Acesso ao Portal do Cliente — " + m.FirmName, Text: body}
}

// DocumentRequestMail notifies a client that a document was requested in the portal.
type DocumentRequestMail struct {
	To            string
	FirmName      string
	ContactName   string
	DocumentLabel string
	PortalURL     string
}

// Build renders the plain-text document-request notification email.
func (m DocumentRequestMail) Build() mail.Message {
	body := fmt.Sprintf(
		"Olá, %s.\n\nO escritório %s solicitou o envio do seguinte documento no Portal do Cliente:\n- %s\n\nAcesse o portal para enviar o arquivo: %s",
		m.ContactName, m.FirmName, m.DocumentLabel, m.PortalURL,
	)
	return mail.Message{Subject: "Solicitação de documento — " + m.FirmName, Text: body}
}

// Mailer sends transactional emails for the client portal (swapped in tests).
type Mailer interface {
	SendLoginCode(ctx context.Context, msg LoginCodeMail) error
	SendDocumentRequest(ctx context.Context, msg DocumentRequestMail) error
}

// DefaultMailer delivers portal emails through go.laravel.com/mail.
type DefaultMailer struct{}

// SendLoginCode sends the magic-link and OTP email.
func (DefaultMailer) SendLoginCode(ctx context.Context, msg LoginCodeMail) error {
	return mail.To(mail.Address{Email: msg.To}).Send(ctx, msg)
}

// SendDocumentRequest sends the document-request notification email.
func (DefaultMailer) SendDocumentRequest(ctx context.Context, msg DocumentRequestMail) error {
	return mail.To(mail.Address{Email: msg.To}).Send(ctx, msg)
}
