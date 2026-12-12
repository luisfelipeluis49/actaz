package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ViewPublications opens the inbox and a publication: `law.publications.view`.
// The case a publication is linked to is checked again (a sealed case stays hidden).
func ViewPublications() auth.Ability[models.User] { return holds(models.PermissionPublicationsView) }

// ManagePublications links, dismisses and derives deadlines:
// `law.publications.manage`.
func ManagePublications() auth.Ability[models.User] {
	return holds(models.PermissionPublicationsManage)
}
