package crmcapture

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/consent"
)

// Consent purposes.
const (
	PurposeSensitiveData = "service_sensitive_data"
	PurposeNewsletter    = "newsletter"
	PurposeWhatsapp      = "whatsapp_messaging"
)

// recordConsents stores one active grant per purpose the lead ticked, with the
// hash of the exact wording shown and the sealed IP and user agent.
func (r *run) recordConsents(contact models.Contact) error {
	texts := consent.Current()
	for purpose, words := range r.ticked(texts) {
		if err := r.recordGrant(contact, purpose, words, texts.Version); err != nil {
			return err
		}
	}

	return r.mirrorWhatsapp(contact.ID)
}

// ticked maps each purpose the lead authorized to its wording.
func (r *run) ticked(texts consent.Texts) map[string]string {
	ticked := map[string]string{}
	if r.payload.Consents.SensitiveData {
		ticked[PurposeSensitiveData] = texts.ServiceSensitiveData
	}

	if r.payload.Consents.Newsletter {
		ticked[PurposeNewsletter] = texts.Newsletter
	}

	return ticked
}

func (r *run) recordGrant(contact models.Contact, purpose, words, version string) error {
	address, hasAddress := NormalizeEmail(r.sender.Email)
	row := models.ContactConsent{
		FirmID: r.firmID, ContactID: contact.ID, Purpose: purpose, Status: "active", TextVersion: version,
		TextHash: consent.Hash(words), RecordedAt: r.now, Channel: r.consentChannel(), RecordedByID: r.payload.ActorUserID,
		IPAddress: sealedText(r.sender.IPAddress), UserAgent: sealedText(r.sender.UserAgent),
	}
	if hasAddress {
		row.AuthorizedAddress = &address
	}

	return model.Create(r.ctx, &row)
}

// mirrorWhatsapp copies an explicit WhatsApp opt-in or opt-out into the
// consent log; a channel never creates messaging permission by itself.
func (r *run) mirrorWhatsapp(contactID int64) error {
	if r.payload.WhatsappOptIn == nil {
		return nil
	}

	if *r.payload.WhatsappOptIn {
		return MirrorWhatsappOptIn(r.ctx, r.firmID, contactID, r.consentChannel(), r.payload.ActorUserID)
	}

	return MirrorWhatsappOptOut(r.ctx, r.firmID, contactID, r.consentChannel(), r.payload.ActorUserID)
}

// Latest is the newest consent row of a purpose, nil when there is none.
func Latest(ctx context.Context, firmID, contactID int64, purpose string) (*models.ContactConsent, error) {
	rows, err := model.Query[models.ContactConsent]().WhereEq("firm_id", firmID).WhereEq("contact_id", contactID).
		WhereEq("purpose", purpose).Latest("id").Limit(1).Get(ctx)
	if err != nil || len(rows) == 0 {
		return nil, err
	}

	return &rows[0], nil
}

// Current is the consent that answers "what did the contact agree to": the
// latest row, except newsletter, which is kept per address and prefers an
// active grant.
func Current(ctx context.Context, firmID, contactID int64, purpose string) (*models.ContactConsent, error) {
	if purpose != PurposeNewsletter {
		return Latest(ctx, firmID, contactID, purpose)
	}

	states, err := NewsletterStates(ctx, firmID, contactID)
	if err != nil || len(states) == 0 {
		return nil, err
	}

	for i := range states {
		if states[i].Status == "active" {
			return &states[i], nil
		}
	}

	return &states[0], nil
}

// NewsletterStates is the newest row of each authorized address, newest first.
func NewsletterStates(ctx context.Context, firmID, contactID int64) ([]models.ContactConsent, error) {
	rows, err := model.Query[models.ContactConsent]().WhereEq("firm_id", firmID).WhereEq("contact_id", contactID).
		WhereEq("purpose", PurposeNewsletter).Latest("id").Get(ctx)

	return newestPerAddress(rows), err
}

func newestPerAddress(rows []models.ContactConsent) []models.ContactConsent {
	seen, states := map[string]bool{}, []models.ContactConsent{}
	for _, row := range rows {
		key := ""
		if row.AuthorizedAddress != nil {
			key = "a:" + *row.AuthorizedAddress
		}

		if !seen[key] {
			seen[key] = true
			states = append(states, row)
		}
	}

	return states
}

// LoadConsentState summarizes what a contact has agreed to.
func LoadConsentState(ctx context.Context, firmID, contactID int64) (ConsentState, error) {
	contact, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("id", contactID).First(ctx)
	if err != nil {
		return ConsentState{}, err
	}

	state := ConsentState{PrivacyAcknowledged: contact.PrivacyAcknowledgedAt != nil}
	if state.ServiceSensitiveData, err = isActive(ctx, firmID, contactID, PurposeSensitiveData); err != nil {
		return state, err
	}

	if state.Newsletter, err = isActive(ctx, firmID, contactID, PurposeNewsletter); err != nil {
		return state, err
	}

	state.WhatsappMessaging, err = whatsappState(ctx, firmID, contactID)

	return state, err
}

func isActive(ctx context.Context, firmID, contactID int64, purpose string) (bool, error) {
	row, err := Current(ctx, firmID, contactID, purpose)

	return row != nil && row.Status == "active", err
}

// whatsappState is false after an opt-out anywhere, true after an active
// opt-in, and nil when the contact never said.
func whatsappState(ctx context.Context, firmID, contactID int64) (*bool, error) {
	row, err := Latest(ctx, firmID, contactID, PurposeWhatsapp)
	if err != nil {
		return nil, err
	}

	optedOut, err := threadOptedOut(ctx, firmID, contactID)
	if err != nil {
		return nil, err
	}

	switch {
	case optedOut || (row != nil && row.Status == "revoked"):
		return ptr(false), nil
	case row != nil && row.Status == "active":
		return ptr(true), nil
	}

	return nil, nil
}

func threadOptedOut(ctx context.Context, firmID, contactID int64) (bool, error) {
	return db.SelectOne[bool](ctx, `SELECT EXISTS (SELECT 1 FROM whatsapp_threads
		WHERE firm_id = ? AND contact_id = ? AND opted_out_at IS NOT NULL)`, firmID, contactID)
}
