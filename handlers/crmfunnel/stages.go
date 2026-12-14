package crmfunnel

import (
	"context"
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// StageName validates creating or renaming a funnel stage.
type StageName struct {
	Name string `json:"name"`
}

// Authorize checks authentication before validation.
func (StageName) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules enforces pt-BR stage name bounds.
func (f *StageName) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Name, rule.Required.Message("Informe o nome da etapa."), rule.Max(80).Message("Use até :max caracteres.")),
	)
}

// StagePosition validates reordering an open funnel stage.
type StagePosition struct {
	Direction string `json:"direction"`
}

// Authorize checks authentication before validation.
func (StagePosition) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules restricts direction to earlier or later.
func (f *StagePosition) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Direction, rule.Required.Message("Escolha uma direção válida."), rule.In("earlier", "later").Message("Escolha uma direção válida.")),
	)
}

// StoreStage handles POST /erp/crm/funil/etapas.
func StoreStage(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageStages()); err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[StageName]()
	if err != nil {
		return web.Fail(err)
	}
	if err := createStage(r, tenancy.FirmID(r), models.CurrentUser(r).ID, strings.TrimSpace(input.Name)); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(BoardPath)
}

type createdStage struct {
	ID       int64 `db:"id"`
	Position int   `db:"position"`
}

func createStage(r *web.Request, firmID, actorID int64, name string) error {
	return db.Transaction(r, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
			return err
		}
		if err := ensureUniqueStageName(ctx, firmID, name, nil); err != nil {
			return err
		}
		created, err := db.SelectOne[createdStage](ctx, `INSERT INTO funnel_stages (firm_id, name, position, kind)
			SELECT ?, ?, COALESCE(MAX(position), -1) + 1, 'open' FROM funnel_stages WHERE firm_id = ? AND kind = 'open'
			RETURNING id, position`, firmID, name, firmID)
		if err != nil {
			return err
		}

		return logStage(ctx, firmID, actorID, "funnel_stage.created", created.ID, map[string]any{"position": created.Position})
	})
}

// UpdateStage handles PATCH /erp/crm/funil/etapas/{id}.
func UpdateStage(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageStages()); err != nil {
		return web.Fail(err)
	}
	stage, err := stageFromRoute(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[StageName]()
	if err != nil {
		return web.Fail(err)
	}
	if err := renameStage(r, stage.FirmID, stage.ID, models.CurrentUser(r).ID, strings.TrimSpace(input.Name)); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(BoardPath)
}

func renameStage(r *web.Request, firmID, stageID, actorID int64, name string) error {
	return db.Transaction(r, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
			return err
		}
		if _, err := crmfunnel.FindStage(ctx, firmID, stageID); err != nil {
			return err
		}
		if err := ensureUniqueStageName(ctx, firmID, name, &stageID); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "UPDATE funnel_stages SET name = ? WHERE firm_id = ? AND id = ?", name, firmID, stageID); err != nil {
			return err
		}

		return logStage(ctx, firmID, actorID, "funnel_stage.renamed", stageID, map[string]any{})
	})
}

// ReorderStage handles PATCH /erp/crm/funil/etapas/{id}/posicao.
func ReorderStage(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageStages()); err != nil {
		return web.Fail(err)
	}
	stage, err := stageFromRoute(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[StagePosition]()
	if err != nil {
		return web.Fail(err)
	}
	if err := swapStagePosition(r, stage.FirmID, stage.ID, models.CurrentUser(r).ID, input.Direction); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(BoardPath)
}

func swapStagePosition(r *web.Request, firmID, stageID, actorID int64, direction string) error {
	return db.Transaction(r, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
			return err
		}
		stage, err := crmfunnel.FindStage(ctx, firmID, stageID)
		if err != nil {
			return err
		}
		if stage.Kind != models.StageOpen {
			return httperr.Field("direction", "Altere a ordem apenas das etapas em aberto.")
		}

		return swapWithNeighbor(ctx, stage, actorID, direction)
	})
}

func swapWithNeighbor(ctx context.Context, stage models.FunnelStage, actorID int64, direction string) error {
	neighbor, err := findNeighborStage(ctx, stage, direction)
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	if _, err := db.Exec(ctx, `UPDATE funnel_stages SET position = CASE WHEN id = ? THEN ?::int ELSE ?::int END
		WHERE firm_id = ? AND id IN (?, ?)`,
		stage.ID, neighbor.Position, stage.Position, stage.FirmID, stage.ID, neighbor.ID); err != nil {
		return err
	}

	return logStage(ctx, stage.FirmID, actorID, "funnel_stage.reordered", stage.ID, map[string]any{
		"from_position": stage.Position, "to_position": neighbor.Position, "swapped_with_stage_id": neighbor.ID,
	})
}

func findNeighborStage(ctx context.Context, stage models.FunnelStage, direction string) (models.FunnelStage, error) {
	q := model.Query[models.FunnelStage]().WhereEq("firm_id", stage.FirmID).WhereEq("kind", models.StageOpen)
	if direction == "earlier" {
		return q.WhereLt("position", stage.Position).OrderByDesc("position").First(ctx)
	}

	return q.WhereGt("position", stage.Position).OrderBy("position").First(ctx)
}

// DestroyStage handles DELETE /erp/crm/funil/etapas/{id}.
func DestroyStage(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageStages()); err != nil {
		return web.Fail(err)
	}
	stage, err := stageFromRoute(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := deleteStage(r, stage.FirmID, stage.ID, models.CurrentUser(r).ID); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(BoardPath)
}

func deleteStage(r *web.Request, firmID, stageID, actorID int64) error {
	return db.Transaction(r, func(ctx context.Context) error {
		if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
			return err
		}
		stage, err := crmfunnel.FindStage(ctx, firmID, stageID)
		if err != nil {
			return err
		}
		if err := checkStageDeletable(ctx, stage); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "DELETE FROM funnel_stages WHERE firm_id = ? AND id = ?", firmID, stageID); err != nil {
			return err
		}

		return logStage(ctx, firmID, actorID, "funnel_stage.removed", stageID, map[string]any{"position": stage.Position})
	})
}

func checkStageDeletable(ctx context.Context, stage models.FunnelStage) error {
	if stage.Kind != models.StageOpen {
		return httperr.Field("stage", "As etapas de ganho e perda não podem ser removidas.")
	}
	hasOpps, err := model.Query[models.Opportunity]().WhereEq("firm_id", stage.FirmID).WhereEq("stage_id", stage.ID).Exists(ctx)
	if err != nil || hasOpps {
		return stageDeleteErr(err, hasOpps, "Mova as oportunidades desta etapa antes de removê-la.")
	}
	otherOpen, err := model.Query[models.FunnelStage]().WhereEq("firm_id", stage.FirmID).WhereEq("kind", models.StageOpen).
		WhereNe("id", stage.ID).Exists(ctx)

	return stageDeleteErr(err, !otherOpen, "Mantenha ao menos uma etapa em aberto para novos atendimentos.")
}

func stageDeleteErr(err error, blocked bool, message string) error {
	if err != nil {
		return err
	}
	if blocked {
		return httperr.Field("stage", message)
	}

	return nil
}

func stageFromRoute(r *web.Request) (models.FunnelStage, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.FunnelStage{}, httperr.NotFound()
	}

	return crmfunnel.FindStage(r, tenancy.FirmID(r), id)
}

func ensureUniqueStageName(ctx context.Context, firmID int64, name string, exceptID *int64) error {
	taken, err := db.SelectOne[bool](ctx, `SELECT EXISTS (
		SELECT 1 FROM funnel_stages
		WHERE firm_id = ? AND funnel_stage_name_key(name) = funnel_stage_name_key(?)
		  AND id IS DISTINCT FROM ?
	)`, firmID, name, exceptID)
	if err != nil {
		return err
	}
	if taken {
		return httperr.Field("name", "Já existe uma etapa com este nome.")
	}

	return nil
}

func logStage(ctx context.Context, firmID, actorID int64, action string, stageID int64, metadata map[string]any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: action, SubjectType: "FunnelStage", SubjectID: &stageID, Metadata: metadata,
	})

	return err
}
