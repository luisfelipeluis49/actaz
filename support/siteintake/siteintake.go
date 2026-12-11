// Package siteintake holds what the public website owns of lead intake: the
// consent and subject-area checks, the field mapping into a capture call, and
// the seam to the CRM capture pipeline.
//
// The pipeline itself (contacts, consents, duplicate matching, hourly caps)
// is CRM's channel_capture service. The application holds it on the services
// container (services.Services.SiteCapturer); until the CRM wave sets it, the
// site answers intake with "unavailable" and never stores a lead.
package siteintake

import (
	"context"
	"errors"

	"github.com/luisfelipeluis49/actaz/support/practiceareas"
)

// ConsentTextVersion is the bundled consent text (resources/consent). A drift
// test keeps it equal to the JSON file.
const ConsentTextVersion = "2026-12-04.v1"

// Channels a website submission is captured under.
const (
	ChannelWebsiteForm    = "website_form"
	ChannelWebsiteChatbot = "website_chatbot"
)

// Messages (pt-BR) of the intake checks.
const (
	MsgConsentVersion = "Atualize a página e confira o novo texto de autorização antes de enviar."
	MsgPracticeArea   = "Selecione uma área do assunto válida."
	MsgUnavailable    = "O atendimento on-line está indisponível no momento."
)

// Consents are the purpose-specific opt-ins the visitor ticked.
type Consents struct {
	SensitiveData bool
	Newsletter    bool
	TextVersion   string
}

// Sender is who submitted, with the evidence kept for the consent record.
type Sender struct {
	Name      string
	Email     string
	Phone     string
	IPAddress string
	UserAgent string
}

// Payload is the submission itself.
type Payload struct {
	EntryPoint          string
	PracticeArea        string
	Subject             string
	Description         string
	PrivacyAcknowledged bool
	Consents            Consents
	NeedsHumanReply     bool
}

// FieldError is a validation error on one form field.
type FieldError struct{ Field, Message string }

func (e *FieldError) Error() string { return e.Field + ": " + e.Message }

// ValidateConsents requires the bundled text version whenever an opt-in is
// ticked, so no authorization is recorded against a text the visitor did not see.
func ValidateConsents(consents Consents) *FieldError {
	if (consents.SensitiveData || consents.Newsletter) && consents.TextVersion != ConsentTextVersion {
		return &FieldError{Field: "consent_text_version", Message: MsgConsentVersion}
	}

	return nil
}

// ValidateArea checks the optional subject area; an empty one means "outro".
func ValidateArea(area string) *FieldError {
	if _, known := practiceareas.ParseOpportunity(area); area != "" && !known {
		return &FieldError{Field: "practice_area", Message: MsgPracticeArea}
	}

	return nil
}

// Capturer stores a submission in the CRM. Implementations scope everything
// by firmID and own the consent evidence, duplicate matching and hourly caps.
type Capturer interface {
	Capture(ctx context.Context, firmID int64, channel string, sender Sender, payload Payload) error
}

// ErrUnavailable is what Unavailable returns.
var ErrUnavailable = errors.New("siteintake: no capture pipeline is configured")

// Unavailable is the capturer the application starts with. The public intake
// answers 503 through it and stores nothing, so SITE intake must not go live
// before the CRM capture pipeline replaces it (docs/migration/site-gaps.md).
type Unavailable struct{}

// Capture always fails with ErrUnavailable.
func (Unavailable) Capture(context.Context, int64, string, Sender, Payload) error {
	return ErrUnavailable
}
