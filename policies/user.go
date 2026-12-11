package policies

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ViewUser allows a user to see their own account, and a team manager to see
// the account of a member of the current firm. Any other user does not exist
// for the caller: 404.
func ViewUser(target *models.User) auth.Ability[models.User] {
	manage := ManageMembers()

	return func(ctx context.Context, user *models.User) error {
		if user.ID == target.ID {
			return nil
		}

		if manage(ctx, user) != nil {
			return auth.DenyAsNotFound()
		}

		member, err := isMember(ctx, target.ID)
		if err != nil || member {
			return err
		}

		return auth.DenyAsNotFound()
	}
}

// isMember reports whether the user has a membership in the current firm.
func isMember(ctx context.Context, userID int64) (bool, error) {
	firm := tenancy.FirmID(ctx)

	return model.Query[models.FirmUser]().WhereEq("firm_id", firm).WhereEq("user_id", userID).Exists(ctx)
}
