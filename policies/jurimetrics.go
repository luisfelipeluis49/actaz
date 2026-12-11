package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// PermissionJurimetrics reads the firm's outcome statistics (#71).
const PermissionJurimetrics = "jurimetria.ver"

// ViewJurimetrics opens the jurimetrics page: `jurimetria.ver`.
func ViewJurimetrics() auth.Ability[models.User] { return holds(PermissionJurimetrics) }
