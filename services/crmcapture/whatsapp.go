package crmcapture

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/consent"
)

// IsWhatsappOptedOut is true when the contact opted out on any channel.
func IsWhatsappOptedOut(ctx context.Context, firmID, contactID int64) (bool, error) {
	state, err := whatsappState(ctx, firmID, contactID)

	return state != nil && !*state, err
}

// MirrorWhatsappOptIn records an explicit opt-in unless the contact already
// opted out or already has an active grant.
func MirrorWhatsappOptIn(ctx context.Context, firmID, contactID int64, channel string, actor *int64) error {
	if out, err := IsWhatsappOptedOut(ctx, firmID, contactID); err != nil || out {
		return err
	}

	latest, err := Latest(ctx, firmID, contactID, PurposeWhatsapp)
	if err != nil || (latest != nil && latest.Status == "active") {
		return err
	}

	return model.Create(ctx, &models.ContactConsent{
		FirmID: firmID, ContactID: contactID, Purpose: PurposeWhatsapp, Status: "active", TextVersion: consent.Current().Version,
		TextHash: consent.Hash(consent.WhatsappInformative), RecordedAt: date.Now(ctx), Channel: channel, RecordedByID: actor,
	})
}

// MirrorWhatsappOptOut closes the threads and revokes an active grant, on an
// opt-out message (SAIR, PARAR) or a staff revocation.
func MirrorWhatsappOptOut(ctx context.Context, firmID, contactID int64, channel string, actor *int64) error {
	now := date.Now(ctx)
	if _, err := db.Exec(ctx, `UPDATE whatsapp_threads SET opted_out_at = COALESCE(opted_out_at, ?), updated_at = ?
		WHERE firm_id = ? AND contact_id = ?`, now, now, firmID, contactID); err != nil {
		return err
	}

	grant, err := Latest(ctx, firmID, contactID, PurposeWhatsapp)
	if err != nil || grant == nil || grant.Status != "active" {
		return err
	}

	return model.Create(ctx, &models.ContactConsent{
		FirmID: firmID, ContactID: contactID, Purpose: PurposeWhatsapp, Status: "revoked", AuthorizedAddress: grant.AuthorizedAddress,
		TextVersion: grant.TextVersion, TextHash: grant.TextHash, RecordedAt: now, Channel: channel, RecordedByID: actor,
		RevokedAt: &now, GrantID: &grant.ID,
	})
}
