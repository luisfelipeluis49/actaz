package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ViewAllFollowUps reports whether the current member can view all firm
// follow-ups (Administrators with contact view access).
func ViewAllFollowUps(ctx context.Context, user *models.User) bool {
	if ViewContacts()(ctx, user) != nil {
		return false
	}
	member := tenancy.From(ctx)

	return member != nil && member.Profile.Name == models.ProfileAdministrator
}

// HandleFollowUp allows the responsible lawyer, supervised assistant, or an
// Administrator to complete or cancel an open follow-up (CRM rule 6, EOAB art. 1º II).
func HandleFollowUp(followUp *models.FollowUp, opp *models.Opportunity) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, followUp.FirmID) {
			return auth.DenyAsNotFound()
		}

		return auth.Allow(canHandleFollowUp(ctx, user, followUp, opp))
	}
}

func canHandleFollowUp(ctx context.Context, user *models.User, followUp *models.FollowUp, opp *models.Opportunity) bool {
	member := tenancy.From(ctx)
	if member == nil {
		return false
	}
	if member.Profile.Name == models.ProfileSupervisedLawyer {
		return AssistOpportunity(opp)(ctx, user) == nil
	}
	if ManageContacts()(ctx, user) != nil {
		return false
	}
	if member.Profile.Name == models.ProfileAdministrator {
		return true
	}

	return member.Profile.Name == models.ProfileAutonomousLawyer &&
		followUp.ResponsibleMemberID != nil && *followUp.ResponsibleMemberID == member.Membership.ID
}
