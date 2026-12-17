package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ViewSignatures allows active firm members to open the Assinaturas page.
func ViewSignatures() auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if user == nil || tenancy.FirmID(ctx) == 0 {
			return auth.Allow(false)
		}

		return auth.Allow(tenancy.From(ctx) != nil)
	}
}

// ManageSignatures checks `assinaturas.gerir` in the current firm.
func ManageSignatures() auth.Ability[models.User] {
	return holds(models.PermissionManageSignatures)
}
