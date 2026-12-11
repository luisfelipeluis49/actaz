package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ViewAnyProfile allows listing the access profiles, which the team page
// offers when changing a member's profile. Profiles are global rows, shared by
// every firm, so the check is the permission alone.
func ViewAnyProfile() auth.Ability[models.User] {
	return ManageMembers()
}

// ViewAnyPermission allows listing the permission keys, an administrator task.
func ViewAnyPermission() auth.Ability[models.User] {
	return holds(PermissionManageUsers)
}
