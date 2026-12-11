// Package policies holds the authorization policies, one file per model. A
// policy function returns an auth.Ability; handlers check it with
// auth.Authorize right after binding their input.
//
// Rules shared by every policy:
//
//   - Permission keys come from the member's profile in the current firm
//     (tenancy.Can); a user without the key is denied with 403.
//   - A record of another firm is denied with 404, the same answer as for an
//     ID that does not exist, so a response never reveals that a record
//     exists (AGENTS.md section 10).
package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys the base policies check.
const (
	PermissionManageUsers = "adm.users.manage"
	PermissionManageTeam  = "equipe.gerir"
)

// holds returns an ability that needs one of keys in the current firm.
func holds(keys ...string) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		return auth.Allow(tenancy.Can(ctx, keys...))
	}
}

// inCurrentFirm reports whether a record owned by firmID belongs to the firm
// the request acts for.
func inCurrentFirm(ctx context.Context, firmID int64) bool {
	firm := tenancy.CurrentFirm(ctx)

	return firm != nil && firm.ID == firmID
}

// inFirmID is the ID of the firm the request acts for, or 0 for none, which
// matches no row.
func inFirmID(ctx context.Context) int64 {
	if firm := tenancy.CurrentFirm(ctx); firm != nil {
		return firm.ID
	}

	return 0
}
