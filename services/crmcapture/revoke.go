package crmcapture

import (
	"context"
	"strconv"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// RevokeConsent appends revocation rows for active grants of purpose, applies
// LGPD art. 11 II "d" retention or clears triage and interaction text, and logs
// the revocation without personal text.
func RevokeConsent(ctx context.Context, firmID, contactID, actorUserID int64, purpose string) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if _, err := db.SelectOne[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, contactID); err != nil {
			return httperr.NotFound()
		}

		return revokeInTx(ctx, firmID, contactID, actorUserID, purpose)
	})
}

func revokeInTx(ctx context.Context, firmID, contactID, actorUserID int64, purpose string) error {
	states, err := consentStates(ctx, firmID, contactID, purpose)
	if err != nil {
		return err
	}
	if len(states) == 0 {
		return httperr.NotFound()
	}
	grants := activeGrants(states)
	if len(grants) == 0 {
		return nil
	}
	disposition, err := revocationDisposition(ctx, firmID, contactID, purpose)
	if err != nil {
		return err
	}
	return applyRevocations(ctx, grants, actorUserID, purpose, disposition)
}

func consentStates(ctx context.Context, firmID, contactID int64, purpose string) ([]models.ContactConsent, error) {
	if purpose == PurposeNewsletter {
		return NewsletterStates(ctx, firmID, contactID)
	}
	row, err := Current(ctx, firmID, contactID, purpose)
	if err != nil || row == nil {
		return nil, err
	}

	return []models.ContactConsent{*row}, nil
}

func activeGrants(states []models.ContactConsent) []models.ContactConsent {
	var grants []models.ContactConsent
	for _, s := range states {
		if s.Status == "active" {
			grants = append(grants, s)
		}
	}

	return grants
}

func revocationDisposition(ctx context.Context, firmID, contactID int64, purpose string) (*string, error) {
	if purpose != PurposeSensitiveData {
		return nil, nil
	}
	grounded, err := crmfunnel.HasProceedingsGround(ctx, firmID, contactID)
	if err != nil {
		return nil, err
	}
	value := "cleared"
	if grounded {
		value = "retained_art_11_ii_d"
	}

	return &value, nil
}

func applyRevocations(ctx context.Context, grants []models.ContactConsent, actorUserID int64, purpose string, disposition *string) error {
	now := date.Now(ctx).UTC()
	for _, prev := range grants {
		if err := revokeOne(ctx, prev, actorUserID, now, disposition); err != nil {
			return err
		}
	}

	return logConsentRevoked(ctx, grants[0].FirmID, grants[0].ContactID, actorUserID, purpose, disposition)
}

func revokeOne(ctx context.Context, prev models.ContactConsent, actorUserID int64, now time.Time, disposition *string) error {
	row := models.ContactConsent{
		FirmID: prev.FirmID, ContactID: prev.ContactID, Purpose: prev.Purpose, Status: "revoked",
		AuthorizedAddress: prev.AuthorizedAddress, TextVersion: prev.TextVersion, TextHash: prev.TextHash,
		RecordedAt: now, Channel: "staff", RecordedByID: &actorUserID, RevokedAt: &now,
		GrantID: &prev.ID, Disposition: disposition,
	}
	if err := model.Create(ctx, &row); err != nil {
		return err
	}
	if err := mirrorWhatsappOptOut(ctx, prev, now); err != nil {
		return err
	}
	if disposition != nil && *disposition == "cleared" {
		return clearSensitiveText(ctx, prev.FirmID, prev.ContactID, row.ID, now)
	}
	return nil
}

func mirrorWhatsappOptOut(ctx context.Context, prev models.ContactConsent, now time.Time) error {
	if prev.Purpose != PurposeWhatsapp {
		return nil
	}
	_, err := db.Exec(ctx, "UPDATE whatsapp_threads SET opted_out_at = COALESCE(opted_out_at, ?), updated_at = ? WHERE firm_id = ? AND contact_id = ?",
		now, now, prev.FirmID, prev.ContactID)
	return err
}

func clearSensitiveText(ctx context.Context, firmID, contactID, revocationID int64, now time.Time) error {
	if _, err := db.Exec(ctx, "UPDATE contacts SET subject = NULL, description = NULL, updated_at = ? WHERE firm_id = ? AND id = ?",
		now, firmID, contactID); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.contact_interaction_revocation', ?, true)", strconv.FormatInt(revocationID, 10)); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "UPDATE contact_interactions SET summary = NULL, summary_cleared_by_id = ? WHERE firm_id = ? AND contact_id = ? AND summary IS NOT NULL",
		revocationID, firmID, contactID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "SELECT set_config('actaz.contact_interaction_revocation', '', true)")

	return err
}

func logConsentRevoked(ctx context.Context, firmID, contactID, actorUserID int64, purpose string, disposition *string) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "contact.consent_revoked",
		SubjectType: "contact", SubjectID: &contactID,
		Metadata: map[string]any{"purpose": purpose, "disposition": disposition},
	})

	return err
}
