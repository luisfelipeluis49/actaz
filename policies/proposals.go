package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ViewProposals allows reading issued proposals on an opportunity.
func ViewProposals() auth.Ability[models.User] { return ViewContacts() }

// CanManageProposals reports whether the member may draft, edit, send, revise,
// accept or reject fee proposals (EOAB art. 1: Administrator or AutonomousLawyer).
func CanManageProposals(ctx context.Context) bool {
	return tenancy.Can(ctx, PermissionViewContacts) && CanPerformLegalTriage(ctx)
}

// ManageProposals gates proposal drafting, editing, calculation and lifecycle actions.
func ManageProposals() auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if err := ViewProposals()(ctx, user); err != nil {
			return err
		}

		return auth.Allow(CanManageProposals(ctx))
	}
}

// CanManageProposalSettings reports whether the member may manage proposal
// templates, OAB seccional minimums, and default UF (Administrator only).
func CanManageProposalSettings(ctx context.Context) bool {
	member := tenancy.From(ctx)

	return member != nil && member.Profile.Name == models.ProfileAdministrator
}

// ManageProposalSettings gates proposal templates and seccional minimum fee tables.
func ManageProposalSettings() auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		return auth.Allow(CanManageProposalSettings(ctx))
	}
}
