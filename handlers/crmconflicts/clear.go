package crmconflicts

import (
	"context"
	"net/http"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// ClearanceInput validates recording an ethical conflict clearance.
type ClearanceInput struct {
	Snapshot      string `json:"snapshot"`
	Justification string `json:"justification"`
}

// Authorize ensures the request is authenticated before field validation.
func (ClearanceInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates snapshot and justification length.
func (f *ClearanceInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Snapshot, rule.Max(64)),
		rule.Field(&f.Justification, rule.Max(2000).Message("Use até :max caracteres.")),
	)
}

// Clear handles POST /erp/crm/funil/oportunidades/{id}/liberacoes-de-conflito.
func Clear(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageConflicts()); err != nil {
		return web.Fail(err)
	}

	return inFunnelTx(r, clearConflicts)
}

func clearConflicts(ctx context.Context, r *web.Request, firmID, id int64) (*web.Response, error) {
	actorID := models.CurrentUser(r).ID
	opp, err := lockForClearance(ctx, r, firmID, id, actorID)
	if err != nil {
		return nil, err
	}
	input, err := r.Validate[ClearanceInput]()
	if err != nil {
		return nil, err
	}
	just := strings.TrimSpace(input.Justification)
	if len([]rune(just)) < 20 {
		return nil, httperr.Field("justification", "Informe uma justificativa com pelo menos 20 caracteres.")
	}

	return applyClearance(ctx, opp, actorID, input.Snapshot, just)
}

func lockForClearance(ctx context.Context, r *web.Request, firmID, id, actorID int64) (models.Opportunity, error) {
	_, err := db.SelectOne[int64](ctx, "SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active FOR SHARE", firmID, actorID)
	if isNoRows(err) {
		return models.Opportunity{}, httperr.Forbidden()
	}
	if err != nil {
		return models.Opportunity{}, err
	}
	opp, err := crmfunnel.LockOpportunity(ctx, firmID, id)
	if err != nil {
		return models.Opportunity{}, err
	}

	return opp, auth.Authorize(r, policies.ClearConflicts(&opp))
}

func applyClearance(ctx context.Context, opp models.Opportunity, actorID int64, snapshot, just string) (*web.Response, error) {
	scr, err := crmconflicts.Screen(ctx, opp, actorID, false)
	if err != nil {
		return nil, err
	}
	if scr.Report.Message != nil {
		return jsonResponse(http.StatusConflict, map[string]any{"message": *scr.Report.Message}), nil
	}
	if !scr.Report.CanClear || scr.Report.Snapshot != snapshot {
		return jsonResponse(http.StatusConflict, map[string]any{"message": crmconflicts.StaleMessage}), nil
	}
	report, err := crmconflicts.RecordClearance(ctx, opp, actorID, scr, just)
	if err != nil {
		return nil, err
	}

	return reportState(ctx, opp, actorID, report)
}
