package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ManageSiteIdentity allows editing the public identity, the website assistant
// and the theme of firmID (FirmPolicy::manage_site_identity and
// FirmSiteThemePolicy::manage). They are not permission keys: the Rust rule is
// the active Administrator profile. Another firm's ID is a 404, checked first,
// the same answer as for an ID that does not exist.
func ManageSiteIdentity(firmID int64) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !inCurrentFirm(ctx, firmID) {
			return auth.DenyAsNotFound()
		}

		member := tenancy.From(ctx)

		return auth.Allow(member != nil && member.Membership.Active && member.Profile.Name == models.ProfileAdministrator)
	}
}
