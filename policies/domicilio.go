package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ViewDomicilios lists Domicílio client companies and communications: law.domicilio.view.
func ViewDomicilios() auth.Ability[models.User] { return holds(models.PermissionDomicilioView) }

// ManageDomicilios configures companies, checklists, representatives and credentials.
func ManageDomicilios() auth.Ability[models.User] { return holds(models.PermissionDomicilioManage) }

// ViewDomicilioCommunication checks view permission plus case visibility.
func ViewDomicilioCommunication(c *models.DomicilioCommunication) auth.Ability[models.User] {
	return domicileCaseAbility(c, models.PermissionDomicilioView)
}

// WorkDomicilioCommunication checks view + case-manage permissions plus case visibility.
func WorkDomicilioCommunication(c *models.DomicilioCommunication) auth.Ability[models.User] {
	return domicileCaseAbility(c, models.PermissionDomicilioView, PermissionCasesManage)
}

// OpenDomicilioCommunication checks view + open permissions plus case visibility.
func OpenDomicilioCommunication(c *models.DomicilioCommunication) auth.Ability[models.User] {
	return domicileCaseAbility(c, models.PermissionDomicilioView, models.PermissionDomicilioOpen)
}

func domicileCaseAbility(c *models.DomicilioCommunication, permissions ...string) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !hasAllPermissions(ctx, permissions) {
			return auth.Allow(false)
		}
		if !inCurrentFirm(ctx, c.FirmID) {
			return auth.DenyAsNotFound()
		}
		visible, err := legalcase.CanViewID(ctx, user.ID, c.FirmID, c.LegalCaseID)
		if err != nil {
			return err
		}
		if !visible {
			return auth.DenyAsNotFound()
		}

		return nil
	}
}

func hasAllPermissions(ctx context.Context, permissions []string) bool {
	for _, perm := range permissions {
		if !tenancy.Can(ctx, perm) {
			return false
		}
	}

	return true
}
