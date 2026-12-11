package sitetheme

import (
	"context"

	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sitetheme"
)

// outcome is how a theme change ended: applied, refused as stale, or failed.
type outcome struct {
	stale bool
	err   error
}

// applyFunc writes one theme change on the locked row, given the revision the
// row moves to and the acting user.
type applyFunc func(ctx context.Context, current models.FirmSiteTheme, next, userID int64) error

// change runs apply on the locked theme row when the submitted revision is the
// stored one (a form built on an older page is stale) and passes it the next
// revision. The whole change, with its audit entry, is one transaction.
func change(r *web.Request, firmID int64, revision *int64, apply applyFunc) outcome {
	var result outcome

	result.err = db.Transaction(r, func(ctx context.Context) error {
		current, err := sitetheme.LockOrCreate(ctx, firmID)
		if err != nil {
			return err
		}

		result.stale = revision == nil || *revision != current.Revision
		if result.stale {
			return nil
		}

		return apply(ctx, current, current.Revision+1, models.CurrentUser(r).ID)
	})

	return result
}

// finish answers a stale revision as a validation error, a failure as an error
// and success as a redirect to the settings with the status message.
func finish(result outcome, status string) *web.Response {
	switch {
	case result.err != nil:
		return web.Fail(result.err)
	case result.stale:
		return web.Invalid("theme_revision", sitetheme.MsgStale)
	}

	return web.Redirect(settingsPath).With("status", status)
}

// revisionAudit is the metadata of a theme reset or asset change.
type revisionAudit struct {
	Revision int64 `json:"revision"`
}

// themeAudit is the metadata of a palette and font change.
type themeAudit struct {
	PaletteKey  string `json:"palette_key"`
	FontPairKey string `json:"font_pair_key"`
	Revision    int64  `json:"revision"`
}

// log appends the audit entry of a theme change in the change's transaction.
func log(ctx context.Context, firmID, user int64, action string, metadata any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &user, Action: action, SubjectType: "Firm", SubjectID: &firmID, Metadata: metadata,
	})

	return err
}
