package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys of the cases module.
const (
	PermissionCasesView     = "law.cases.view"
	PermissionCasesManage   = "law.cases.manage"
	PermissionSealedManage  = "law.cases.sealed.manage"
	PermissionAllCasesView  = "law.cases.all.view"
	PermissionErasureManage = "law.erasure_requests.manage"
)

// ViewCases opens the case list; a member without `law.cases.view` gets 403.
func ViewCases() auth.Ability[models.User] { return holds(PermissionCasesView) }

// CreateCase registers a case; a member without `law.cases.manage` gets 403.
func CreateCase() auth.Ability[models.User] { return holds(PermissionCasesManage) }

// ManageSealed seals, unseals and edits the allow-list (`law.cases.sealed.manage`).
func ManageSealed() auth.Ability[models.User] { return holds(PermissionSealedManage) }

// ViewCase opens one case. Handlers load it with legalcase.FindVisible first, so
// a case the member may not see is a 404 before this answers 403.
func ViewCase(c *models.LegalCase) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !tenancy.Can(ctx, PermissionCasesView) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}

		return canView(ctx, c)
	}
}

// UpdateCase edits a case: `law.cases.manage` on a case the member may see.
func UpdateCase(c *models.LegalCase) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !tenancy.Can(ctx, PermissionCasesManage) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}

		return canView(ctx, c)
	}
}

// LiftSecrecy records the lifting of a sealed case's secrecy and releases it to
// the firm (#81 F6): editing the case and managing sealed cases, on a sealed case
// the member may see.
func LiftSecrecy(c *models.LegalCase) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !c.IsSealed || !tenancy.Can(ctx, PermissionSealedManage) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}

		return UpdateCase(c)(ctx, user)
	}
}

// ManageCaseMembers edits the allow-list: `law.cases.sealed.manage` on a case
// the member may see (handlers load it with FindVisible first, so a non-member
// gets 404).
func ManageCaseMembers(c *models.LegalCase) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !tenancy.Can(ctx, PermissionSealedManage) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}

		return canView(ctx, c)
	}
}

// ManageStrictSeal turns strict secrecy on or off (#99, ADR 0017): a sealed case
// whose allow-list holds the member, who is a partner (`law.cases.sealed.manage`)
// or the case's responsible lawyer; firm owners and administrators
// (`law.cases.all.view`) may always. Requiring the allow-list means nobody locks
// themselves out, and a partner who only sees the case through the partner
// exception cannot use it.
func ManageStrictSeal(c *models.LegalCase) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !c.IsSealed || !tenancy.Can(ctx, PermissionCasesView) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}
		if tenancy.Can(ctx, PermissionAllCasesView) {
			return nil
		}
		member, err := legalcase.IsMember(ctx, c.ID, user.ID)
		if err != nil {
			return err
		}
		responsible := c.ResponsibleUserID != nil && *c.ResponsibleUserID == user.ID
		if !member || (!responsible && !tenancy.Can(ctx, PermissionSealedManage)) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}

		return nil
	}
}

// canView denies with 404 unless the member may see the case.
func canView(ctx context.Context, c *models.LegalCase) error {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return auth.DenyAsNotFound()
	}
	visible, err := viewer.CanView(ctx, c)
	if err != nil {
		return err
	}
	if !visible {
		return auth.DenyAsNotFound()
	}

	return nil
}
