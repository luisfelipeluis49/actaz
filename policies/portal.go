package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ManagePortal allows inviting, suspending, revoking, and curating client-portal access.
func ManagePortal() auth.Ability[models.User] { return holds(models.PermissionManagePortal) }
