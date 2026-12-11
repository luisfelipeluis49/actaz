package sitesettings

import (
	"context"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/brphone"
)

// Change is what the identity form sends. A nil TransferMechanism keeps the
// saved one; TransferDestination keeps it when not Present and clears it when
// Present with an empty value.
type Change struct {
	ResponsibleName     *string
	Registrations       []models.OabRegistration
	RevocationEmail     *string
	RevocationPhone     *string
	TransferMechanism   *string
	DestinationPresent  bool
	TransferDestination *string
}

// Blank is nil for an empty or whitespace-only value, and the trimmed text otherwise.
func Blank(value string) *string {
	if value = strings.TrimSpace(value); value != "" {
		return &value
	}

	return nil
}

// Save stores the identity of firmID and logs it. The assistant opt-in, its
// evidence and every AI and connector setting are copied from the locked row,
// never from the form, so a stale form cannot re-enable what another
// administrator disabled.
func Save(ctx context.Context, firmID, userID int64, change Change) (*Refusal, error) {
	var refusal *Refusal

	err := db.Transaction(ctx, func(ctx context.Context) error {
		firm, err := lockFirm(ctx, firmID)
		if err != nil {
			return err
		}

		refusal, err = saveLocked(ctx, &firm, userID, change)

		return err
	})

	return refusal, err
}

// saveLocked validates the change against the locked firm and stores it.
func saveLocked(ctx context.Context, firm *models.Firm, userID int64, change Change) (*Refusal, error) {
	identity, refused := apply(firm.SiteIdentity(), change)
	if refused == nil {
		var err error

		refused, err = checkRevocation(ctx, firm, identity)
		if err != nil {
			return nil, err
		}
	}

	if refused != nil {
		return refused, nil
	}

	return nil, store(ctx, firm.ID, userID, identity, "firm.site_identity_updated", identityAudit{Published: identity.Published()})
}

// lockFirm reads the firm with its row locked.
func lockFirm(ctx context.Context, firmID int64) (models.Firm, error) {
	return model.Query[models.Firm]().WhereEq("id", firmID).LockForUpdate().First(ctx)
}

// apply layers the change over the saved identity and bumps the transfer
// revision when the mechanism or the destination moved.
func apply(previous models.PublicSiteIdentity, change Change) (models.PublicSiteIdentity, *Refusal) {
	next := previous
	next.ResponsibleName, next.Registrations = change.ResponsibleName, change.Registrations
	next.RevocationEmail, next.RevocationPhone = change.RevocationEmail, change.RevocationPhone

	if change.TransferMechanism != nil {
		next.TransferMechanism = change.TransferMechanism
	}

	if change.DestinationPresent {
		next.TransferDestinationCountries = change.TransferDestination
	}

	return withTransferRevision(previous, next)
}

// withTransferRevision bumps the revision a confirmation depends on when the
// transfer settings moved, which is refused while a feature relies on them.
func withTransferRevision(previous, next models.PublicSiteIdentity) (models.PublicSiteIdentity, *Refusal) {
	if sameText(next.TransferMechanism, previous.TransferMechanism) &&
		sameText(next.TransferDestinationCountries, previous.TransferDestinationCountries) {
		return next, nil
	}

	if previous.WebsiteAssistantEnabled || previous.ErpAIEnabled {
		return previous, transferLocked(previous)
	}

	next.TransferSettingsRevision = previous.TransferSettingsRevision + 1

	return next, nil
}

func transferLocked(previous models.PublicSiteIdentity) *Refusal {
	if previous.ErpAIEnabled {
		return &Refusal{Field: "transfer_destination_countries", Message: MsgDisableErpAIFirst}
	}

	return &Refusal{Field: "transfer_destination_countries", Message: MsgDisableAssistantFirst}
}

func sameText(a, b *string) bool {
	if a == nil || b == nil {
		return a == b
	}

	return *a == *b
}

// identityAudit is the metadata of an identity save.
type identityAudit struct {
	Published bool `json:"published"`
}

// assistantAudit is the metadata of enabling or disabling the assistant.
type assistantAudit struct {
	Kind string `json:"kind"`
}

// consentProbe is the row of the existence query in checkRevocation.
type consentProbe struct {
	One int
}

// checkRevocation keeps a channel for consent revocation while consents exist:
// removing the last one would leave visitors no way to withdraw.
func checkRevocation(ctx context.Context, firm *models.Firm, next models.PublicSiteIdentity) (*Refusal, error) {
	if next.RevocationEmail != nil || next.RevocationPhone != nil || HasLegacyRevocationContact(firm) {
		return nil, nil
	}

	rows, err := db.Select[consentProbe](ctx, "SELECT 1 AS one FROM contact_consents WHERE firm_id = ? LIMIT 1", firm.ID)
	if err != nil || len(rows) == 0 {
		return nil, err
	}

	return &Refusal{Field: "revocation_email", Message: MsgRevocationRequired}, nil
}

// IsLegacyInstitutionalFirm is true for the one firm whose privacy page showed
// the institutional e-mail before public identities existed.
//
// WHY: the Rust app hard-coded this firm's slug in its privacy controller and
// settings save (the `legacy_institutional_email` rule). Behaviour must match
// until that firm saves an explicit revocation channel; the slug is the
// config constant, not a literal, so there is one place to change.
// TODO(site-gaps.md "Remove the legacy firm rule"): replace by a firm setting
// and delete this function once the firm has its own revocation e-mail.
func IsLegacyInstitutionalFirm(firm *models.Firm) bool {
	return firm.Slug == config.DefaultFirmSlug
}

// HasLegacyRevocationContact is true for the legacy institutional firm and for
// a firm with a valid phone.
func HasLegacyRevocationContact(firm *models.Firm) bool {
	return IsLegacyInstitutionalFirm(firm) || (firm.Phone != nil && brphone.Normalize(*firm.Phone) != "")
}

// store writes the identity and its audit entry in the caller's transaction.
func store(ctx context.Context, firmID, userID int64, identity models.PublicSiteIdentity, action string, metadata any) error {
	value := db.NewJSON(identity)

	if _, err := db.Exec(ctx, "UPDATE firms SET public_site_identity = ?, updated_at = ? WHERE id = ?", value, date.Now(ctx), firmID); err != nil {
		return err
	}

	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: action, SubjectType: "Firm", SubjectID: &firmID, Metadata: metadata,
	})

	return err
}
