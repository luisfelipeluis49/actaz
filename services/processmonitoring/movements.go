package processmonitoring

import (
	"context"
	"database/sql"
	"errors"
	"net/http"

	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Handling represents a human action on a court movement.
type Handling int

// Supported movement handling transitions.
const (
	HandlingRead Handling = iota
	HandlingTriage
)

func (h Handling) target() string {
	if h == HandlingRead {
		return models.MovementLida
	}

	return models.MovementTriada
}

type lockedMovement struct {
	Status   string `db:"status"`
	Revision int64  `db:"revision"`
}

// HandleMovement advances a movement along nova -> lida -> triada (or nova -> triada).
func HandleMovement(ctx context.Context, firmID, legalCaseID, actorUserID, movementID, revision int64, handling Handling) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		row, err := lockMovement(ctx, firmID, legalCaseID, movementID)
		if err != nil {
			return err
		}
		if err := validateTransition(row, revision, handling); err != nil {
			return err
		}
		target := handling.target()
		if err := updateMovementStatus(ctx, firmID, movementID, actorUserID, handling, target); err != nil {
			return err
		}

		return recordMovementActivity(ctx, firmID, actorUserID, target, movementID, legalCaseID, row.Status)
	})
}

const lockMovementSQL = `SELECT movement.status, movement.revision
	FROM process_movements AS movement
	JOIN process_monitors AS monitor ON monitor.firm_id = movement.firm_id AND monitor.id = movement.monitor_id
	WHERE movement.firm_id = ? AND movement.id = ? AND monitor.legal_case_id = ?
	FOR UPDATE OF movement`

func lockMovement(ctx context.Context, firmID, legalCaseID, movementID int64) (lockedMovement, error) {
	row, err := db.SelectOne[lockedMovement](ctx, lockMovementSQL, firmID, movementID, legalCaseID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedMovement{}, httperr.NotFound()
	}

	return row, err
}

func validateTransition(row lockedMovement, revision int64, handling Handling) error {
	if row.Revision != revision {
		return &web.Error{Status: http.StatusConflict, Message: "Este andamento foi alterado em outra aba. Recarregue a página e tente novamente."}
	}
	allowed := row.Status == models.MovementNova || (handling == HandlingTriage && row.Status == models.MovementLida)
	if !allowed {
		return &web.Error{Status: http.StatusConflict, Message: "Este andamento já foi tratado."}
	}

	return nil
}

func updateMovementStatus(ctx context.Context, firmID, movementID, actorID int64, handling Handling, target string) error {
	col := "triaged_by_user_id"
	if handling == HandlingRead {
		col = "read_by_user_id"
	}
	sqlStmt := "UPDATE process_movements SET status = ?, " + col + " = ?, handled_at = now(), revision = revision + 1 WHERE firm_id = ? AND id = ?"
	_, err := db.Exec(ctx, sqlStmt, target, actorID, firmID, movementID)

	return err
}

func recordMovementActivity(ctx context.Context, firmID, actorID int64, target string, movementID, caseID int64, from string) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "process_movement." + target,
		SubjectType: models.SubjectProcessMovement, SubjectID: &movementID,
		Metadata: map[string]any{"legal_case_id": caseID, "from_status": from},
	})

	return err
}
