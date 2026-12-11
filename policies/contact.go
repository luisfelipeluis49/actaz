package policies

import (
	"context"
	"slices"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys of the CRM.
const (
	PermissionViewContacts   = "crm.contacts.view"
	PermissionManageContacts = "crm.contacts.manage"
	PermissionManageFunnel   = "crm.funnel.manage"
)

// ViewContacts allows listing and reading the firm's contacts.
func ViewContacts() auth.Ability[models.User] { return holds(PermissionViewContacts) }

// ManageContacts allows creating contacts and recording interactions and
// consents. It does not allow erasing them.
func ManageContacts() auth.Ability[models.User] { return holds(PermissionManageContacts) }

// legalProfiles may erase and merge contacts: only a lawyer decides what the
// firm may stop keeping (LGPD art. 16, EOAB art. 34).
var legalProfiles = []string{models.ProfileAdministrator, models.ProfileAutonomousLawyer, "EmployedLawyer"}

// EraseContact allows erasing or merging a contact, a lawyer's decision.
func EraseContact() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		member := tenancy.From(ctx)

		return auth.Allow(member != nil && slices.Contains(legalProfiles, member.Profile.Name))
	}
}

// CanPerformLegalTriage tells whether the member may see and write the sealed
// triage text: an administrator or an autonomous lawyer only.
func CanPerformLegalTriage(ctx context.Context) bool {
	member := tenancy.From(ctx)

	return member != nil && (member.Profile.Name == models.ProfileAdministrator || member.Profile.Name == models.ProfileAutonomousLawyer)
}
