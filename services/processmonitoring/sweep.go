package processmonitoring

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"slices"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

const (
	maxPerRun            = 300
	maxMovementsPerFetch = 500
	maxDescriptionRunes  = 4000
	maxCodeRunes         = 40
	maxSourceIDRunes     = 160
)

// SweepReport summarizes one daily sweep run.
type SweepReport struct {
	Checked      int
	Failed       int
	NewMovements int
	Notified     int
	RateLimited  bool
}

type dueMonitor struct {
	FirmID             int64                   `db:"firm_id"`
	ID                 int64                   `db:"id"`
	CNJNumberEncrypted crypt.Encrypted[string] `db:"cnj_number_encrypted"`
	Tribunal           string                  `db:"tribunal"`
}

const selectDueSQL = `SELECT firm_id, id, cnj_number_encrypted, tribunal
	FROM process_monitors
	WHERE active AND provider = ?
		AND NOT EXISTS (SELECT 1 FROM legal_cases AS c WHERE c.firm_id = process_monitors.firm_id
			AND c.id = process_monitors.legal_case_id AND c.is_sealed)
		AND (last_checked_at IS NULL OR last_checked_at <= now() - interval '20 hours')
	ORDER BY last_checked_at ASC NULLS FIRST, id ASC
	LIMIT ?`

// Sweep checks due active monitors for source, skipping sealed cases and stopping on 429.
func Sweep(ctx context.Context, source processmonitoringapi.Source, limiter *processmonitoringapi.ProviderLimiter) (SweepReport, error) {
	due, err := db.Select[dueMonitor](ctx, selectDueSQL, source.Key(), maxPerRun)
	if err != nil {
		return SweepReport{}, err
	}
	var report SweepReport
	for _, monitor := range due {
		stop, err := sweepOne(ctx, monitor, source, limiter, &report)
		if err != nil {
			return report, err
		}
		if stop {
			break
		}
	}

	return report, nil
}

func sweepOne(ctx context.Context, m dueMonitor, source processmonitoringapi.Source, limiter *processmonitoringapi.ProviderLimiter, report *SweepReport) (bool, error) {
	digits := processmonitoringapi.DigitsOnly(m.CNJNumberEncrypted.Value)
	if len(digits) != 20 {
		report.Checked++
		report.Failed++
		return false, recordFailure(ctx, m, processmonitoringapi.ReasonInvalidCNJ)
	}
	if err := limiter.Acquire(ctx); err != nil {
		return false, err
	}
	report.Checked++
	movements, err := source.Fetch(ctx, processmonitoringapi.MovementQuery{CNJDigits: digits, Tribunal: m.Tribunal})
	if err != nil {
		return handleFetchError(ctx, m, err, limiter, report)
	}

	return false, recordSuccess(ctx, m, source.Key(), movements, report)
}

func handleFetchError(ctx context.Context, m dueMonitor, err error, limiter *processmonitoringapi.ProviderLimiter, report *SweepReport) (bool, error) {
	reason := processmonitoringapi.ReasonUnavailable
	var srcErr *processmonitoringapi.SourceError
	if errors.As(err, &srcErr) {
		reason = srcErr.Reason
	}
	if dbErr := recordFailure(ctx, m, reason); dbErr != nil {
		return false, dbErr
	}
	report.Failed++
	if reason == processmonitoringapi.ReasonRateLimited {
		limiter.Pause()
		report.RateLimited = true
		return true, nil
	}

	return false, nil
}

func recordFailure(ctx context.Context, m dueMonitor, reason string) error {
	_, err := db.Exec(ctx,
		"UPDATE process_monitors SET last_checked_at = now(), last_error = ?, consecutive_failures = consecutive_failures + 1, updated_at = now() WHERE firm_id = ? AND id = ? AND active",
		reason, m.FirmID, m.ID)

	return err
}

type lockedForSync struct {
	LegalCaseID     int64  `db:"legal_case_id"`
	CreatedByUserID *int64 `db:"created_by_user_id"`
	Active          bool   `db:"active"`
	FirstSync       bool   `db:"first_sync"`
}

func recordSuccess(ctx context.Context, m dueMonitor, sourceKey string, movements []processmonitoringapi.RawMovement, report *SweepReport) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		locked, ok, err := lockMonitorForSync(ctx, m.FirmID, m.ID)
		if err != nil || !ok {
			return err
		}
		newCount, err := insertMovements(ctx, m, sourceKey, initialStatus(locked.FirstSync), movements)
		if err != nil {
			return err
		}

		return finishMonitorSync(ctx, m, locked, newCount, report)
	})
}

func finishMonitorSync(ctx context.Context, m dueMonitor, locked lockedForSync, newCount int, report *SweepReport) error {
	if err := markMonitorHealthy(ctx, m.FirmID, m.ID); err != nil {
		return err
	}
	report.NewMovements += newCount
	if newCount > 0 && !locked.FirstSync {
		notified, err := notifyRecipients(ctx, m.FirmID, locked.LegalCaseID, locked.CreatedByUserID, newCount)
		report.Notified += notified
		return err
	}

	return nil
}

func lockMonitorForSync(ctx context.Context, firmID, monitorID int64) (lockedForSync, bool, error) {
	locked, err := db.SelectOne[lockedForSync](ctx,
		"SELECT legal_case_id, created_by_user_id, active, (last_checked_at IS NULL) AS first_sync FROM process_monitors WHERE firm_id = ? AND id = ? FOR UPDATE",
		firmID, monitorID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedForSync{}, false, nil
	}
	if err != nil || !locked.Active {
		return lockedForSync{}, false, err
	}

	return locked, true, nil
}

func initialStatus(firstSync bool) string {
	if firstSync {
		return models.MovementLida
	}

	return models.MovementNova
}

func insertMovements(ctx context.Context, m dueMonitor, sourceKey, status string, movements []processmonitoringapi.RawMovement) (int, error) {
	limit := min(len(movements), maxMovementsPerFetch)
	newCount := 0
	for _, mv := range movements[:limit] {
		inserted, err := insertOneMovement(ctx, m, sourceKey, status, mv)
		if err != nil {
			return newCount, err
		}
		if inserted {
			newCount++
		}
	}

	return newCount, nil
}

const insertMovementSQL = `INSERT INTO process_movements
		(firm_id, monitor_id, source, source_movement_id, occurred_at, code, description_encrypted, raw_sha256, status)
	VALUES (?, ?, ?, ?, to_timestamp(?::double precision), ?, ?, ?, ?)
	ON CONFLICT (firm_id, source, source_movement_id) DO NOTHING
	RETURNING id`

func insertOneMovement(ctx context.Context, m dueMonitor, sourceKey, status string, mv processmonitoringapi.RawMovement) (bool, error) {
	sourceID := strings.TrimSpace(mv.SourceMovementID)
	if sourceID == "" || runeLen(sourceID) > maxSourceIDRunes || strings.TrimSpace(mv.Description) == "" {
		return false, nil
	}
	encDesc, digest, err := sealMovement(ctx, m.FirmID, mv)
	if err != nil {
		return false, err
	}
	_, err = db.SelectOne[int64](ctx, insertMovementSQL,
		m.FirmID, m.ID, sourceKey, sourceID, float64(mv.OccurredUnix), movementCode(mv.Code), encDesc, digest, status)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}

	return err == nil, err
}

func sealMovement(ctx context.Context, firmID int64, mv processmonitoringapi.RawMovement) (string, string, error) {
	encDesc, err := crypt.EncryptString(ctx, truncateRunes(mv.Description, maxDescriptionRunes))
	if err != nil {
		return "", "", err
	}
	digest, err := sealed.IndexOf(ctx, sealed.LabelMovementDigest, firmID, canonicalMovement(mv))

	return encDesc, digest, err
}

func markMonitorHealthy(ctx context.Context, firmID, monitorID int64) error {
	_, err := db.Exec(ctx,
		"UPDATE process_monitors SET last_checked_at = now(), last_error = NULL, consecutive_failures = 0, updated_at = now() WHERE firm_id = ? AND id = ?",
		firmID, monitorID)

	return err
}

func notifyRecipients(ctx context.Context, firmID, caseID int64, enabledBy *int64, newCount int) (int, error) {
	users, err := recipientsFor(ctx, firmID, caseID, enabledBy)
	if err != nil {
		return 0, err
	}
	title := "Novos andamentos em processo monitorado"
	body := fmt.Sprintf("%d andamento(s) aguardam triagem. Nenhum prazo é criado automaticamente.", newCount)
	link := fmt.Sprintf("/erp/juridico/cases/%d", caseID)
	for _, userID := range users {
		_, err := db.Exec(ctx,
			"INSERT INTO in_app_notifications (firm_id, user_id, kind, title, body, link_url) VALUES (?, ?, ?, ?, ?, ?)",
			firmID, userID, models.NotificationKindProcess, title, body, link)
		if err != nil {
			return 0, err
		}
	}

	return len(users), nil
}

const candidateTeamSQL = `SELECT user_id FROM case_members WHERE firm_id = ? AND legal_case_id = ?
	UNION
	SELECT responsible_user_id FROM legal_cases WHERE firm_id = ? AND id = ? AND responsible_user_id IS NOT NULL`

func recipientsFor(ctx context.Context, firmID, caseID int64, enabledBy *int64) ([]int64, error) {
	candidates, err := db.Select[int64](ctx, candidateTeamSQL, firmID, caseID, firmID, caseID)
	if err != nil {
		return nil, err
	}
	if enabledBy != nil {
		candidates = append(candidates, *enabledBy)
	}
	slices.Sort(candidates)
	candidates = slices.Compact(candidates)

	return filterActiveVisibleRecipients(ctx, firmID, caseID, candidates)
}

func filterActiveVisibleRecipients(ctx context.Context, firmID, caseID int64, candidates []int64) ([]int64, error) {
	var users []int64
	for _, userID := range candidates {
		ok, err := canNotifyUser(ctx, firmID, caseID, userID)
		if err != nil {
			return nil, err
		}
		if ok {
			users = append(users, userID)
		}
	}

	return users, nil
}

func canNotifyUser(ctx context.Context, firmID, caseID, userID int64) (bool, error) {
	rows, err := db.Select[int](ctx,
		"SELECT 1 FROM firm_user WHERE firm_id = ? AND user_id = ? AND active AND status = 'ativo' AND removed_at IS NULL LIMIT 1",
		firmID, userID)
	if err != nil || len(rows) == 0 {
		return false, err
	}

	return legalcase.CanViewID(ctx, userID, firmID, &caseID)
}

func canonicalMovement(mv processmonitoringapi.RawMovement) string {
	code := ""
	if mv.Code != nil {
		code = *mv.Code
	}

	return fmt.Sprintf("%s\n%d\n%s\n%s", mv.SourceMovementID, mv.OccurredUnix, code, mv.Description)
}

func movementCode(code *string) *string {
	if code == nil {
		return nil
	}
	trimmed := truncateRunes(strings.TrimSpace(*code), maxCodeRunes)
	if trimmed == "" {
		return nil
	}

	return &trimmed
}

func runeLen(s string) int { return len([]rune(s)) }

func truncateRunes(s string, max int) string {
	runes := []rune(s)
	if len(runes) <= max {
		return s
	}

	return string(runes[:max])
}
