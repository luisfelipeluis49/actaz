package crmfunnel

import (
	"context"
	"net/http"
	"slices"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// MoveInput validates a funnel card stage move.
type MoveInput struct {
	StageID    int64   `json:"stage_id"`
	LossReason *string `json:"loss_reason"`
}

// Authorize passes authenticated users to the handler's opportunity move checks.
func (MoveInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules ensures stage_id is present.
func (f *MoveInput) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.StageID, rule.Required))
}

// Move handles PATCH /erp/crm/funil/oportunidades/{id}/etapa.
func Move(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}
	opp, err := findOpportunityFromRoute(r)
	if err == nil {
		err = authorizeMoveTarget(r, opp)
	}
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[MoveInput]()
	if err != nil {
		return web.Fail(err)
	}

	return executeMove(r, opp.FirmID, opp.ID, input)
}

func findOpportunityFromRoute(r *web.Request) (models.Opportunity, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.Opportunity{}, httperr.NotFound()
	}

	return crmfunnel.FindOpportunity(r, tenancy.FirmID(r), id)
}

func authorizeMoveTarget(r *web.Request, opp models.Opportunity) error {
	if policies.IsAssistant(r, &opp) {
		return nil
	}
	member := tenancy.From(r)
	if member != nil && member.Membership.SupervisionKind != nil {
		return httperr.Forbidden()
	}

	return auth.Authorize(r, policies.ManageFunnel())
}

func executeMove(r *web.Request, firmID, oppID int64, input MoveInput) *web.Response {
	if _, err := crmfunnel.FindStage(r, firmID, input.StageID); err != nil {
		return web.Fail(err)
	}
	newlyWon, conflict, err := runMoveTx(r, firmID, oppID, input)
	if err != nil {
		return web.Fail(err)
	}
	if conflict != nil {
		return conflictResponse(conflict)
	}
	if newlyWon {
		flashPendingChecklistItems(r, firmID, oppID)
	}

	return web.Redirect(BoardPath)
}

func conflictResponse(report *crmconflicts.Report) *web.Response {
	if report.Message == nil {
		msg := crmconflicts.BlockMessage
		report.Message = &msg
	}

	return web.JSON(report).WithStatus(http.StatusConflict)
}

func flashPendingChecklistItems(r *web.Request, firmID, oppID int64) {
	if items, err := crmfunnel.RequiredPendingChecklistItems(r, firmID, oppID); err == nil && len(items) > 0 {
		inertia.Flash(r, "intake_pending_items", items)
	}
}

func runMoveTx(r *web.Request, firmID, oppID int64, input MoveInput) (bool, *crmconflicts.Report, error) {
	var newlyWon bool
	var conflict *crmconflicts.Report
	err := db.Transaction(r, func(ctx context.Context) error {
		var txErr error
		newlyWon, conflict, txErr = performMoveInTx(ctx, r, firmID, oppID, input)

		return txErr
	})

	return newlyWon, conflict, err
}

func performMoveInTx(ctx context.Context, r *web.Request, firmID, oppID int64, input MoveInput) (bool, *crmconflicts.Report, error) {
	if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
		return false, nil, err
	}
	opp, err := lockMoveEntities(ctx, firmID, oppID)
	if err != nil {
		return false, nil, err
	}
	stage, _, reason, err := validateLockedMove(ctx, r, opp, input)
	if err != nil {
		return false, nil, err
	}
	newlyWon := stage.Kind == models.StageWon && stage.ID != opp.StageID
	conflict, err := crmfunnel.MoveToStage(ctx, opp, stage, models.CurrentUser(r).ID, reason)

	return newlyWon, conflict, err
}

func lockMoveEntities(ctx context.Context, firmID, oppID int64) (models.Opportunity, error) {
	opp, err := crmfunnel.FindOpportunity(ctx, firmID, oppID)
	if err != nil {
		return models.Opportunity{}, err
	}
	if _, err := db.SelectOne[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, opp.ContactID); err != nil {
		return models.Opportunity{}, httperr.NotFound()
	}

	return crmfunnel.LockOpportunity(ctx, firmID, oppID)
}

func validateLockedMove(ctx context.Context, r *web.Request, opp models.Opportunity, input MoveInput) (models.FunnelStage, models.FunnelStage, *string, error) {
	if err := authorizeMoveTarget(r, opp); err != nil {
		return models.FunnelStage{}, models.FunnelStage{}, nil, err
	}
	stage, err := crmfunnel.FindStage(ctx, opp.FirmID, input.StageID)
	if err != nil {
		return models.FunnelStage{}, models.FunnelStage{}, nil, err
	}
	current, err := crmfunnel.FindStage(ctx, opp.FirmID, opp.StageID)
	if err != nil {
		return models.FunnelStage{}, models.FunnelStage{}, nil, err
	}
	if err := checkStageRoleRestriction(r, opp, current, stage); err != nil {
		return models.FunnelStage{}, models.FunnelStage{}, nil, err
	}
	reason, err := validateLossReason(current, stage, input.LossReason)

	return stage, current, reason, err
}

func checkStageRoleRestriction(r *web.Request, opp models.Opportunity, current, stage models.FunnelStage) error {
	assisted := policies.IsAssistant(r, &opp)
	if assisted && (stage.Kind != models.StageOpen || current.Kind != models.StageOpen) {
		return httperr.Forbidden()
	}
	if !assisted && (stage.LawyerOnly || current.LawyerOnly) && !policies.CanPerformLegalTriage(r) {
		return httperr.Forbidden()
	}
	if current.ID != stage.ID && current.Kind != models.StageOpen && stage.Kind != models.StageOpen {
		return httperr.Field("stage_id", "Reabra a oportunidade antes de registrar outro desfecho.")
	}

	return nil
}

func validateLossReason(current, stage models.FunnelStage, raw *string) (*string, error) {
	_ = current
	var reason *string
	if raw != nil && strings.TrimSpace(*raw) != "" {
		v := strings.TrimSpace(*raw)
		reason = &v
	}
	if stage.Kind == models.StageLost && (reason == nil || !slices.Contains(models.LossReasons, *reason)) {
		return nil, httperr.Field("loss_reason", "Selecione um motivo de perda válido.")
	}
	if stage.Kind != models.StageLost && reason != nil {
		return nil, httperr.Field("loss_reason", "Informe o motivo somente ao registrar uma perda.")
	}

	return reason, nil
}
