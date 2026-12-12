package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ViewDeadlines opens the deadline list and its details: `law.cases.view`.
func ViewDeadlines() auth.Ability[models.User] { return holds(PermissionCasesView) }

// CreateDeadline stores a computed deadline and reads the live preview:
// `law.cases.manage`.
func CreateDeadline() auth.Ability[models.User] { return holds(PermissionCasesManage) }
