package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ViewCourtEvents opens the hearings and examinations page: `law.cases.view`.
// The case behind each record is checked again, so a sealed case stays hidden.
func ViewCourtEvents() auth.Ability[models.User] { return holds(PermissionCasesView) }

// ManageCourtEvents creates, edits and deletes hearings and examinations and
// derives their deadlines: `law.cases.manage`.
func ManageCourtEvents() auth.Ability[models.User] { return holds(PermissionCasesManage) }
