// Package membermail is the e-mail that invites a person to a firm's team.
package membermail

import (
	"fmt"

	"go.laravel.com/mail"
)

// Invite carries the accept link of a team invitation.
type Invite struct {
	FirmName    string
	InviteeName string
	AcceptURL   string
	TTLDays     int64
}

// Build renders the plain-text invitation.
func (m Invite) Build() mail.Message {
	body := fmt.Sprintf("Olá, %s.\n\n"+
		"Você foi convidado para integrar a equipe do escritório %s no ActaZ.\n\n"+
		"Acesse o link abaixo para aceitar o convite e definir sua senha:\n%s\n\n"+
		"Este convite expira em %d dias.\n"+
		"Se você não esperava este convite, ignore esta mensagem.",
		m.InviteeName, m.FirmName, m.AcceptURL, m.TTLDays)

	return mail.Message{Subject: "Convite para a equipe — " + m.FirmName, Text: body}
}
