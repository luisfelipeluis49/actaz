package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// Permission keys of the court credentials vault.
const (
	PermissionCredentialsView   = "law.credentials.view"
	PermissionCredentialsManage = "law.credentials.manage"
)

// ViewCredentials opens the vault list; a member without the key gets 403.
func ViewCredentials() auth.Ability[models.User] { return holds(PermissionCredentialsView) }

// CreateCredential stores a credential; a member without the key gets 403.
func CreateCredential() auth.Ability[models.User] { return holds(PermissionCredentialsManage) }

// RevealCredential reads the login and password: the view permission on a
// credential whose case (if any) the member may see.
func RevealCredential(c *models.CourtCredential) auth.Ability[models.User] {
	return credentialAbility(PermissionCredentialsView, c)
}

// ChangeCredential updates or deletes a credential: the manage permission on a
// credential whose case (if any) the member may see.
func ChangeCredential(c *models.CourtCredential) auth.Ability[models.User] {
	return credentialAbility(PermissionCredentialsManage, c)
}

func credentialAbility(permission string, c *models.CourtCredential) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if err := holds(permission)(ctx, user); err != nil {
			return err
		}

		return caseVisible(ctx, c.LegalCaseID)
	}
}

// caseVisible lets an unlinked credential through and hides one whose case the
// member may not see.
func caseVisible(ctx context.Context, caseID *int64) error {
	if caseID == nil {
		return nil
	}
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return auth.DenyAsNotFound()
	}
	visible, err := viewer.CanViewCase(ctx, *caseID)
	if err != nil {
		return err
	}
	if !visible {
		return auth.DenyAsNotFound()
	}

	return nil
}
