// Package processmonitoring implements court-movement monitoring (#70, ADR 0073).
package processmonitoring

import (
	"context"
	"database/sql"
	"errors"
	"net/http"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
)

const notMonitorableMsg = "Este processo não pode ser monitorado."

// Enable turns on (or re-enables) monitoring for a judicial, non-sealed case.
func Enable(ctx context.Context, firmID, actorUserID int64, lc *models.LegalCase, provider string) (int64, error) {
	q, err := buildEnableQuery(lc)
	if err != nil {
		return 0, err
	}
	sealedDigits, err := crypt.EncryptString(ctx, q.CNJDigits)
	if err != nil {
		return 0, err
	}
	id, err := upsertMonitor(ctx, firmID, lc.ID, actorUserID, sealedDigits, q.Tribunal, provider)
	if err != nil {
		return 0, err
	}
	if err := recordMonitorActivity(ctx, firmID, actorUserID, "process_monitor.enabled", id, map[string]any{"provider": provider}); err != nil {
		return 0, err
	}

	return id, nil
}

func buildEnableQuery(lc *models.LegalCase) (processmonitoringapi.MovementQuery, error) {
	if !lc.IsJudicial() || lc.IsSealed {
		return processmonitoringapi.MovementQuery{}, httperr.Field("legal_case_id", notMonitorableMsg)
	}
	raw := legalcase.TextOf(lc).CaseNumber
	if raw == nil {
		return processmonitoringapi.MovementQuery{}, httperr.Field("legal_case_id", "O processo precisa de um número CNJ válido para ser monitorado.")
	}
	number, err := cnj.Parse(*raw)
	if err != nil {
		return processmonitoringapi.MovementQuery{}, httperr.Field("legal_case_id", "O processo precisa de um número CNJ válido para ser monitorado.")
	}

	return processmonitoringapi.QueryFor(number), nil
}

const upsertMonitorSQL = `INSERT INTO process_monitors (firm_id, legal_case_id, cnj_number_encrypted, tribunal, provider, created_by_user_id)
	VALUES (?, ?, ?, ?, ?, ?)
	ON CONFLICT (firm_id, legal_case_id) DO UPDATE
		SET active = TRUE, cnj_number_encrypted = EXCLUDED.cnj_number_encrypted,
			tribunal = EXCLUDED.tribunal, provider = EXCLUDED.provider, last_error = NULL,
			consecutive_failures = 0, last_checked_at = NULL, revision = process_monitors.revision + 1,
			updated_at = now()
		WHERE process_monitors.active = FALSE
	RETURNING id`

func upsertMonitor(ctx context.Context, firmID, caseID, actorID int64, sealedDigits, tribunal, provider string) (int64, error) {
	id, err := db.SelectOne[int64](ctx, upsertMonitorSQL, firmID, caseID, sealedDigits, tribunal, provider, actorID)
	if errors.Is(err, sql.ErrNoRows) {
		return 0, &web.Error{Status: http.StatusConflict, Message: "Este processo já está sendo monitorado."}
	}

	return id, err
}

// MonitorCaseID returns the legal_case_id for monitorID in firmID, or 404.
func MonitorCaseID(ctx context.Context, firmID, monitorID int64) (int64, error) {
	id, err := db.SelectOne[int64](ctx, "SELECT legal_case_id FROM process_monitors WHERE firm_id = ? AND id = ?", firmID, monitorID)
	if errors.Is(err, sql.ErrNoRows) {
		return 0, httperr.NotFound()
	}

	return id, err
}

type lockedMonitor struct {
	LegalCaseID int64 `db:"legal_case_id"`
	Active      bool  `db:"active"`
	Revision    int64 `db:"revision"`
}

// Deactivate turns off a monitor under FOR UPDATE and revision check.
func Deactivate(ctx context.Context, firmID, actorUserID, monitorID, revision int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		row, err := lockMonitor(ctx, firmID, monitorID)
		if err != nil {
			return err
		}
		if err := validateDeactivate(row, revision); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "UPDATE process_monitors SET active = FALSE, revision = revision + 1, updated_at = now() WHERE firm_id = ? AND id = ?", firmID, monitorID); err != nil {
			return err
		}

		return recordMonitorActivity(ctx, firmID, actorUserID, "process_monitor.disabled", monitorID, map[string]any{"legal_case_id": row.LegalCaseID})
	})
}

func lockMonitor(ctx context.Context, firmID, monitorID int64) (lockedMonitor, error) {
	row, err := db.SelectOne[lockedMonitor](ctx, "SELECT legal_case_id, active, revision FROM process_monitors WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, monitorID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedMonitor{}, httperr.NotFound()
	}

	return row, err
}

func validateDeactivate(row lockedMonitor, revision int64) error {
	if row.Revision != revision {
		return &web.Error{Status: http.StatusConflict, Message: "Este monitoramento foi alterado em outra aba. Recarregue a página e tente novamente."}
	}
	if !row.Active {
		return &web.Error{Status: http.StatusConflict, Message: "Este monitoramento já está desativado."}
	}

	return nil
}

func recordMonitorActivity(ctx context.Context, firmID, actorID int64, action string, id int64, meta map[string]any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: action,
		SubjectType: models.SubjectProcessMonitor, SubjectID: &id, Metadata: meta,
	})

	return err
}
