package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ManageOABRegistrations allows registering OAB numbers for the firm's members:
// the users screen permission, with no record named.
func ManageOABRegistrations() auth.Ability[models.User] {
	return holds(PermissionManageUsers)
}

// ManageOABRegistration allows changing one registration. A registration of
// another firm is a 404.
func ManageOABRegistration(row *models.MemberOABRegistration) auth.Ability[models.User] {
	manage := ManageOABRegistrations()

	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, row.FirmID) {
			return auth.DenyAsNotFound()
		}

		return manage(ctx, user)
	}
}
