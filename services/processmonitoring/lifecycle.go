package processmonitoring

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// ExportedMovement is one non-sealed movement included in a contact's LGPD export.
type ExportedMovement struct {
	OccurredAt  string  `json:"occurred_at"`
	Code        *string `json:"code"`
	Description string  `json:"description"`
	Status      string  `json:"status"`
}

// PseudonymizeMemberIn clears user references on monitors and movements during member removal.
func PseudonymizeMemberIn(ctx context.Context, firmID, userID int64) error {
	if _, err := db.Exec(ctx, "UPDATE process_monitors SET created_by_user_id = NULL, updated_at = now() WHERE firm_id = ? AND created_by_user_id = ?", firmID, userID); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "UPDATE process_movements SET read_by_user_id = NULL WHERE firm_id = ? AND read_by_user_id = ?", firmID, userID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "UPDATE process_movements SET triaged_by_user_id = NULL WHERE firm_id = ? AND triaged_by_user_id = ?", firmID, userID)

	return err
}

type exportRow struct {
	OccurredAt           string                  `db:"occurred_at"`
	Code                 *string                 `db:"code"`
	DescriptionEncrypted crypt.Encrypted[string] `db:"description_encrypted"`
	Status               string                  `db:"status"`
}

const exportMovementsSQL = `SELECT to_char(movement.occurred_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS occurred_at,
		movement.code, movement.description_encrypted, movement.status
	FROM process_movements AS movement
	JOIN process_monitors AS monitor ON monitor.firm_id = movement.firm_id AND monitor.id = movement.monitor_id
	JOIN legal_cases AS lc ON lc.firm_id = monitor.firm_id AND lc.id = monitor.legal_case_id
	WHERE movement.firm_id = ? AND lc.contact_id = ?
		AND lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'
	ORDER BY movement.occurred_at DESC, movement.id DESC
	LIMIT 1000`

// ExportForContact returns movements for a contact's non-sealed, normal-confidentiality cases.
func ExportForContact(ctx context.Context, firmID, contactID int64) ([]ExportedMovement, error) {
	rows, err := db.Select[exportRow](ctx, exportMovementsSQL, firmID, contactID)
	if err != nil {
		return nil, err
	}
	out := make([]ExportedMovement, 0, len(rows))
	for _, row := range rows {
		out = append(out, ExportedMovement{
			OccurredAt: row.OccurredAt, Code: row.Code,
			Description: row.DescriptionEncrypted.Value, Status: row.Status,
		})
	}

	return out, nil
}

const purgeMonitorSQL = `DELETE FROM process_monitors m USING legal_cases c
	WHERE m.legal_case_id = c.id AND m.firm_id = c.firm_id
		AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < ?
		AND c.id = ? AND c.firm_id = ?`

// PurgeCase deletes process_monitors (and cascading movements) for a finally archived/closed case >= 5 years old.
func PurgeCase(ctx context.Context, today date.Date, lc *models.LegalCase) (int64, error) {
	cutoff := domicilio.RetentionCutoff(today)
	res, err := db.Exec(ctx, purgeMonitorSQL, cutoff, lc.ID, lc.FirmID)
	if err != nil {
		return 0, err
	}

	return res.RowsAffected()
}

// KeyRotators returns the sealed.ServiceRotator for process_monitors.cnj_number_encrypted.
// process_movements.description_encrypted is ModeDirect and rotated by the registry.
func KeyRotators() []sealed.ServiceRotator {
	return []sealed.ServiceRotator{
		{Name: "process_monitors", Run: rotateMonitorCNJ},
	}
}

type monitorKeyRow struct {
	FirmID             int64                   `db:"firm_id"`
	ID                 int64                   `db:"id"`
	CNJNumberEncrypted crypt.Encrypted[string] `db:"cnj_number_encrypted"`
}

func rotateMonitorCNJ(ctx context.Context, dryRun bool) (int64, error) {
	var changed int64
	err := db.Transaction(ctx, func(ctx context.Context) error {
		rows, err := db.Select[monitorKeyRow](ctx, "SELECT firm_id, id, cnj_number_encrypted FROM process_monitors ORDER BY firm_id, id FOR UPDATE")
		if err != nil {
			return err
		}
		changed, err = rotateMonitorRows(ctx, rows, dryRun)

		return err
	})

	return changed, err
}

func rotateMonitorRows(ctx context.Context, rows []monitorKeyRow, dryRun bool) (int64, error) {
	var changed int64
	for _, row := range rows {
		did, err := rotateOneMonitor(ctx, row, dryRun)
		if err != nil {
			return changed, err
		}
		if did {
			changed++
		}
	}

	return changed, nil
}

func rotateOneMonitor(ctx context.Context, row monitorKeyRow, dryRun bool) (bool, error) {
	if !row.CNJNumberEncrypted.UsesPreviousKey() {
		return false, nil
	}
	if dryRun {
		return true, nil
	}
	rewrapped, err := crypt.EncryptString(ctx, row.CNJNumberEncrypted.Value)
	if err != nil {
		return false, err
	}
	_, err = db.Exec(ctx, "UPDATE process_monitors SET cnj_number_encrypted = ? WHERE firm_id = ? AND id = ?", rewrapped, row.FirmID, row.ID)

	return err == nil, err
}
