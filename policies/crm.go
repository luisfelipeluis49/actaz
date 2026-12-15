package policies

import (
	"context"
	"slices"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ViewContact allows viewing a single contact of the current firm (404 otherwise).
func ViewContact(contact *models.Contact) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, contact.FirmID) {
			return auth.DenyAsNotFound()
		}

		return ViewContacts()(ctx, user)
	}
}

// CanEraseContact reports whether the member may erase or merge contacts.
func CanEraseContact(ctx context.Context) bool {
	member := tenancy.From(ctx)

	return member != nil && slices.Contains(legalProfiles, member.Profile.Name)
}

// ViewCrmConflictRecords allows Administrators to view retained CRM conflict records.
func ViewCrmConflictRecords() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		member := tenancy.From(ctx)

		return auth.Allow(member != nil && member.Profile.Name == models.ProfileAdministrator)
	}
}

// ManageFunnel allows moving non-lawyer-only funnel cards.
func ManageFunnel() auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if err := ViewContacts()(ctx, user); err != nil {
			return err
		}

		return auth.Allow(tenancy.Can(ctx, PermissionManageFunnel))
	}
}

// ManageLegalFunnel allows creating or editing opportunities (lawyer profile + crm.funnel.manage).
func ManageLegalFunnel() auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if err := ManageFunnel()(ctx, user); err != nil {
			return err
		}

		return auth.Allow(CanPerformLegalTriage(ctx))
	}
}

// AssistOpportunity allows an active supervised member assigned as assistant to act on the opportunity.
func AssistOpportunity(opportunity *models.Opportunity) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, opportunity.FirmID) {
			return auth.DenyAsNotFound()
		}
		if err := ViewContacts()(ctx, user); err != nil {
			return err
		}

		return auth.Allow(IsAssistant(ctx, opportunity))
	}
}

// IsAssistant reports whether the request's member is the active supervised assistant of opportunity.
func IsAssistant(ctx context.Context, opportunity *models.Opportunity) bool {
	member := tenancy.From(ctx)
	if member == nil || !inCurrentFirm(ctx, opportunity.FirmID) || member.Membership.SupervisionKind == nil {
		return false
	}
	sup, assist, resp := member.Membership.SupervisorMembershipID, opportunity.AssistantMembershipID, opportunity.ResponsibleMemberID

	return assist != nil && *assist == member.Membership.ID && sup != nil && resp != nil && *sup == *resp
}

// ManageStages allows configuring funnel stages (Administrator + crm.funnel.manage).
func ManageStages() auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		member := tenancy.From(ctx)

		return auth.Allow(member != nil && member.Profile.Name == models.ProfileAdministrator && tenancy.Can(ctx, PermissionManageFunnel))
	}
}

// ManageChecklistTemplates allows administrators to manage intake checklist templates.
func ManageChecklistTemplates() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		member := tenancy.From(ctx)
		if member != nil && member.Profile.Name == models.ProfileAdministrator {
			return nil
		}

		return auth.Deny("Apenas administradores podem gerenciar modelos de checklist.")
	}
}

// ManageChecklists allows applying checklists and updating items (crm.contacts.manage).
func ManageChecklists() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if tenancy.Can(ctx, PermissionManageContacts) {
			return nil
		}

		return auth.Deny("Você precisa de permissão para editar contatos para alterar checklists.")
	}
}

// CanManageConflicts reports whether the member may screen and manage conflict parties.
func CanManageConflicts(ctx context.Context) bool {
	return tenancy.Can(ctx, PermissionManageContacts) && CanPerformLegalTriage(ctx)
}

// ManageConflicts allows screening and managing conflict parties (crm.contacts.manage + legal triage).
func ManageConflicts() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		return auth.Allow(CanManageConflicts(ctx))
	}
}

// ViewCrmReports allows Administrators to view CRM conversion reports (CRM rule 15).
func ViewCrmReports() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		member := tenancy.From(ctx)
		if member != nil && member.Profile.Name == models.ProfileAdministrator {
			return nil
		}

		return auth.Deny("Apenas administradores podem acessar os relatórios de conversão.")
	}
}

// ClearConflicts allows clearing conflict hits on opportunity.
func ClearConflicts(opportunity *models.Opportunity) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !inCurrentFirm(ctx, opportunity.FirmID) {
			return auth.DenyAsNotFound()
		}

		return auth.Allow(CanClearConflicts(ctx, opportunity))
	}
}

// CanClearConflicts reports whether the member may record a conflict clearance for opportunity.
func CanClearConflicts(ctx context.Context, opportunity *models.Opportunity) bool {
	member := tenancy.From(ctx)
	if member == nil || !CanManageConflicts(ctx) {
		return false
	}
	if member.Profile.Name == models.ProfileAdministrator {
		return true
	}

	return opportunity.ResponsibleMemberID != nil && *opportunity.ResponsibleMemberID == member.Membership.ID
}

// ManageDistribution reports whether the member may manage lead distribution and practice areas.
func ManageDistribution() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		member := tenancy.From(ctx)

		return auth.Allow(member != nil && member.Profile.Name == models.ProfileAdministrator)
	}
}

// SetAssistant allows an Administrator or the opportunity's responsible
// AutonomousLawyer to assign or clear its supervised assistant.
func SetAssistant(opportunity *models.Opportunity) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !inCurrentFirm(ctx, opportunity.FirmID) {
			return auth.DenyAsNotFound()
		}
		member := tenancy.From(ctx)
		if member == nil {
			return auth.Allow(false)
		}
		if member.Profile.Name == models.ProfileAdministrator {
			return nil
		}

		return auth.Allow(member.Profile.Name == models.ProfileAutonomousLawyer &&
			opportunity.ResponsibleMemberID != nil && *opportunity.ResponsibleMemberID == member.Membership.ID)
	}
}
