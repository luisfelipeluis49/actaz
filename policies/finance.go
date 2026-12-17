package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys for finance.
const (
	PermissionFinanceView   = "finance.view"
	PermissionFinanceManage = "finance.manage"
)

// ViewFinance allows reading finance records in the current firm.
func ViewFinance() auth.Ability[models.User] { return holds(PermissionFinanceView) }

// ManageFinance allows creating and updating finance titles and case fees.
func ManageFinance() auth.Ability[models.User] { return holds(PermissionFinanceManage) }

// AdministerFinanceAccounts is the Rust `administer_accounts` and `view_book`
// check: the Administrator profile, not a permission key.
func AdministerFinanceAccounts() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		member := tenancy.From(ctx)

		return auth.Allow(member != nil && member.Profile.Name == models.ProfileAdministrator)
	}
}

// ViewFinanceBook allows the accountant exports and books (Administrator only).
func ViewFinanceBook() auth.Ability[models.User] { return AdministerFinanceAccounts() }
