package sitesettings

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// SetAssistant enables or disables the website assistant. Enabling needs a
// published identity, a saved transfer mechanism and destination, and the
// revision of the transfer settings the administrator confirmed; the date and
// the user are recorded as the LGPD international-transfer evidence.
func SetAssistant(ctx context.Context, firmID, userID int64, enable bool, revision *uint64) (refusal *Refusal, err error) {
	err = db.Transaction(ctx, func(ctx context.Context) error {
		firm, err := lockFirm(ctx, firmID)
		if err != nil {
			return err
		}

		identity, action, refused := toggle(ctx, firm.SiteIdentity(), userID, enable, revision)
		if refused != nil || action == "" {
			refusal = refused

			return nil
		}

		return store(ctx, firmID, userID, identity, "firm."+action, assistantAudit{Kind: action})
	})

	return
}

// toggle returns the new identity and the audit action, or "" when nothing changes.
func toggle(ctx context.Context, identity models.PublicSiteIdentity, userID int64, enable bool, revision *uint64) (models.PublicSiteIdentity, string, *Refusal) {
	switch {
	case enable && !identity.WebsiteAssistantEnabled:
		if refused := checkEnable(identity, revision); refused != nil {
			return identity, "", refused
		}

		return confirmed(ctx, identity, userID), "website_assistant_enabled", nil
	case !enable && identity.WebsiteAssistantEnabled:
		identity.WebsiteAssistantEnabled = false

		return identity, "website_assistant_disabled", nil
	}

	return identity, "", nil
}

// confirmed records the date and the user of the international-transfer opt-in.
func confirmed(ctx context.Context, identity models.PublicSiteIdentity, userID int64) models.PublicSiteIdentity {
	today := date.Now(ctx).In(sao()).Format("2006-01-02")
	identity.WebsiteAssistantEnabled = true
	identity.TransferBasisConfirmedOn, identity.TransferBasisConfirmedBy = &today, &userID

	return identity
}

func checkEnable(identity models.PublicSiteIdentity, revision *uint64) *Refusal {
	if !identity.Published() || identity.TransferMechanism == nil || !filledText(identity.TransferDestinationCountries) {
		return &Refusal{Field: "transfer_destination_countries", Message: MsgAssistantTransfer}
	}

	if revision == nil || *revision != identity.TransferSettingsRevision {
		return &Refusal{Field: "transfer_destination_countries", Message: MsgAssistantStale}
	}

	return nil
}

func filledText(value *string) bool { return value != nil && Blank(*value) != nil }
