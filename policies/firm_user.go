package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ManageMembers allows managing the firm's team: invites, suspensions and
// profile changes. It does not name a record, so a user without the key is
// denied with 403; the record is then looked up inside the firm.
func ManageMembers() auth.Ability[models.User] {
	return holds(PermissionManageUsers, PermissionManageTeam)
}

// ManageMember allows managing one membership. A membership of another firm is
// a 404, whatever the user's permissions.
func ManageMember(member *models.FirmUser) auth.Ability[models.User] {
	manage := ManageMembers()

	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, member.FirmID) {
			return auth.DenyAsNotFound()
		}

		return manage(ctx, user)
	}
}
