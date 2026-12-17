package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys for finance and sucumbência distribution.
const (
	PermissionFinanceView       = "finance.view"
	PermissionFinanceManage     = "finance.manage"
	PermissionFinanceAccounts   = "adm.finances.manage"
	PermissionManageDistribute  = "adm.users.manage"
)

// ViewFinance allows reading finance records in the current firm.
func ViewFinance() auth.Ability[models.User] { return holds(PermissionFinanceView) }

// ManageFinance allows creating and updating finance titles and case fees.
func ManageFinance() auth.Ability[models.User] { return holds(PermissionFinanceManage) }

// AdministerFinanceAccounts allows cancelling fee events and administering accounts.
func AdministerFinanceAccounts() auth.Ability[models.User] {
	return holds(PermissionFinanceAccounts)
}

// ManageDistribution allows managing sucumbência split agreements and member vínculos.
func ManageDistribution() auth.Ability[models.User] {
	return holds(PermissionManageDistribute, PermissionManageTeam)
}

// ViewCaseFees checks finance.view and case visibility (returning 403 when finance.view is missing).
func ViewCaseFees(c *models.LegalCase) auth.Ability[models.User] {
	return caseFeeAbility(c, PermissionFinanceView)
}

// ManageCaseFees checks finance.manage and case visibility.
func ManageCaseFees(c *models.LegalCase) auth.Ability[models.User] {
	return caseFeeAbility(c, PermissionFinanceManage)
}

func caseFeeAbility(c *models.LegalCase, perm string) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !tenancy.Can(ctx, perm) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}
		if !tenancy.Can(ctx, PermissionCasesView) {
			return auth.Deny("Você não tem permissão para esta ação.")
		}

		return canView(ctx, c)
	}
}
