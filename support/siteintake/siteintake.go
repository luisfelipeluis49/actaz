// Package siteintake holds what the public website owns of lead intake: the
// consent and subject-area checks, the field mapping into a capture call, and
// the seam to the CRM capture pipeline.
//
// The pipeline itself (contacts, consents, duplicate matching, hourly caps)
// is CRM's channel_capture service. Until the CRM wave registers it, the
// site answers intake with "unavailable" and never stores a lead.
package siteintake

import (
	"context"
	"errors"
	"sync"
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

// OpportunityAreas are the subject areas of a lead (models::opportunity::PRACTICE_AREAS).
var OpportunityAreas = []string{
	"civel", "trabalhista", "previdenciario", "criminal", "familia", "tributario", "empresarial", "consumidor", "outro",
}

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
		return &FieldError{"consent_text_version", MsgConsentVersion}
	}

	return nil
}

// ValidateArea checks the optional subject area; an empty one means "outro".
func ValidateArea(area string) *FieldError {
	if area == "" {
		return nil
	}

	for _, known := range OpportunityAreas {
		if known == area {
			return nil
		}
	}

	return &FieldError{"practice_area", MsgPracticeArea}
}

// Capturer stores a submission in the CRM. Implementations scope everything
// by firmID and own the consent evidence, duplicate matching and hourly caps.
type Capturer interface {
	Capture(ctx context.Context, firmID int64, channel string, sender Sender, payload Payload) error
}

// ErrUnavailable is what the default capturer returns.
var ErrUnavailable = errors.New("siteintake: no capture pipeline is registered")

type unavailable struct{}

func (unavailable) Capture(context.Context, int64, string, Sender, Payload) error {
	return ErrUnavailable
}

var (
	mutex    sync.RWMutex
	capturer Capturer = unavailable{}
)

// Register installs the capture pipeline; a nil Capturer restores the default.
func Register(next Capturer) {
	mutex.Lock()
	defer mutex.Unlock()

	if next == nil {
		next = unavailable{}
	}

	capturer = next
}

// Current is the registered capture pipeline.
func Current() Capturer {
	mutex.RLock()
	defer mutex.RUnlock()

	return capturer
}
