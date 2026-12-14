package policies

import (
	"context"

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

// AuditPublications views the caderno reconciliation audit: `law.publications.audit`.
func AuditPublications() auth.Ability[models.User] {
	return holds(models.PermissionPublicationsAudit)
}

// ViewReview opens a publication review (and lists them): `law.cases.view`;
// the deadline's case is checked again, so a sealed case stays hidden.
func ViewReview() auth.Ability[models.User] { return holds(PermissionCasesView) }

// ManageReview checks the case-management permission before loading a review.
func ManageReview() auth.Ability[models.User] { return holds(PermissionCasesManage) }

// DecideReview keeps, recalculates or cancels a flagged deadline: only a pending
// review, once, with `law.cases.manage`.
func DecideReview(rv *models.PublicationReview) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !rv.IsPending() {
			return auth.Allow(false)
		}

		return holds(PermissionCasesManage)(ctx, user)
	}
}
