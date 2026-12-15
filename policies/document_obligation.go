package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// PermissionManageObligations gates creating, closing, snoozing, and reassigning obligations.
const PermissionManageObligations = models.PermissionManageObligations

// ViewDocumentObligations allows any active member of the current firm to view the page.
func ViewDocumentObligations() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		member := tenancy.From(ctx)
		ok := member != nil && member.Membership.Active && member.Membership.Status == models.MemberActive

		return auth.Allow(ok)
	}
}

// ManageDocumentObligations checks `vencimentos.gerir` in the current firm.
func ManageDocumentObligations() auth.Ability[models.User] {
	return holds(PermissionManageObligations)
}

// ActOnDocumentObligation checks firm ownership (404 otherwise) and either `vencimentos.gerir` or responsibility.
func ActOnDocumentObligation(ob *models.DocumentObligation) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, ob.FirmID) {
			return auth.DenyAsNotFound()
		}
		can := tenancy.Can(ctx, PermissionManageObligations) ||
			(ob.ResponsibleUserID != nil && *ob.ResponsibleUserID == user.ID)

		return auth.Allow(can)
	}
}
