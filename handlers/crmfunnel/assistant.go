package crmfunnel

import (
	"context"
	"database/sql"
	"errors"
	"fmt"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// AssistantInput validates assigning or clearing a supervised assistant.
type AssistantInput struct {
	AssistantMembershipID *int64 `json:"assistant_membership_id"`
}

// Authorize passes authenticated users to the handler's SetAssistant check.
func (AssistantInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules allows nil (clearing) or an integer membership ID.
func (f *AssistantInput) Rules() validation.Rules { return validation.For(f) }

// SetAssistant handles PUT /erp/crm/oportunidades/{id}/assistente.
func SetAssistant(r *web.Request) *web.Response {
	opp, err := findOpportunityFromRoute(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := auth.Authorize(r, policies.SetAssistant(&opp)); err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[AssistantInput]()
	if err != nil {
		return web.Fail(err)
	}
	contactID, err := runSetAssistantTx(r, opp.FirmID, opp.ID, input.AssistantMembershipID)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(fmt.Sprintf("/erp/crm/contacts/%d", contactID))
}

func runSetAssistantTx(r *web.Request, firmID, oppID int64, assistantID *int64) (int64, error) {
	var contactID int64
	err := db.Transaction(r, func(ctx context.Context) error {
		var txErr error
		contactID, txErr = performSetAssistant(ctx, r, firmID, oppID, assistantID)

		return txErr
	})

	return contactID, err
}

func performSetAssistant(ctx context.Context, r *web.Request, firmID, oppID int64, assistantID *int64) (int64, error) {
	if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
		return 0, err
	}
	opp, err := lockMoveEntities(ctx, firmID, oppID)
	if err != nil {
		return 0, err
	}
	if err := auth.Authorize(r, policies.SetAssistant(&opp)); err != nil {
		return 0, err
	}
	if err := validateAssistantCandidate(ctx, opp, assistantID); err != nil {
		return 0, err
	}

	return opp.ContactID, updateOpportunityAssistant(ctx, r, opp, assistantID)
}

func validateAssistantCandidate(ctx context.Context, opp models.Opportunity, assistantID *int64) error {
	if assistantID == nil {
		return nil
	}
	member, err := db.SelectOne[models.FirmUser](ctx,
		"SELECT * FROM firm_user WHERE firm_id = ? AND id = ? FOR SHARE", opp.FirmID, *assistantID)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}
	if err != nil {
		return err
	}
	if !isEligibleAssistant(member, opp.ResponsibleMemberID) {
		return httperr.Field("assistant_membership_id", "Selecione um membro ativo supervisionado pelo responsável.")
	}

	return nil
}

func isEligibleAssistant(member models.FirmUser, responsibleID *int64) bool {
	if !member.Active || member.RemovedAt != nil || member.SupervisionKind == nil {
		return false
	}

	return member.SupervisorMembershipID != nil && responsibleID != nil && *member.SupervisorMembershipID == *responsibleID
}

func updateOpportunityAssistant(ctx context.Context, r *web.Request, opp models.Opportunity, assistantID *int64) error {
	_, err := db.Exec(ctx,
		"UPDATE opportunities SET assistant_membership_id = ?, updated_at = now() WHERE firm_id = ? AND id = ?",
		assistantID, opp.FirmID, opp.ID)
	if err != nil {
		return err
	}
	userID := models.CurrentUser(r).ID
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &opp.FirmID, UserID: &userID, Action: "opportunity.assistant_set",
		SubjectType: "opportunity", SubjectID: &opp.ID,
		Metadata: map[string]any{"opportunity_id": opp.ID, "assistant_membership_id": assistantID},
	})

	return err
}
