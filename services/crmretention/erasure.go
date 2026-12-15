package crmretention

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

const sweepLockKey int64 = 1_130_001

// RequestErasure immediately erases a lead when no legal hold or retention blocks it.
func RequestErasure(ctx context.Context, firmID, contactID, actorID int64) (bool, error) {
	today := date.Of(date.Now(ctx).In(zone.Location))
	var erased bool
	err := db.Transaction(ctx, func(txCtx context.Context) error {
		var txErr error
		erased, txErr = requestErasureInTx(txCtx, firmID, contactID, actorID, today)

		return txErr
	})

	return erased, err
}

func requestErasureInTx(ctx context.Context, firmID, contactID, actorID int64, today date.Date) (bool, error) {
	if _, err := lockContact(ctx, firmID, contactID); err != nil {
		return false, err
	}
	row, err := db.SelectOne[stateRow](ctx, dueStateSQL, firmID, contactID)
	if errors.Is(err, sql.ErrNoRows) {
		return false, httperr.NotFound()
	}
	if err != nil {
		return false, err
	}
	if isErasureBlocked(row, today) {
		return false, auditRetention(ctx, firmID, contactID, &actorID, "crm.contact.erasure_refused", "erasure_request", false)
	}

	return true, runAndCleanErasure(ctx, firmID, contactID, today, "erasure_request", &actorID)
}

func runAndCleanErasure(ctx context.Context, firmID, contactID int64, today date.Date, basis string, actorID *int64) error {
	paths, err := processErasure(ctx, firmID, contactID, today, basis, actorID)
	if err != nil {
		return err
	}
	deleteVaultObjects(ctx, paths)

	return nil
}

func isErasureBlocked(s stateRow, today date.Date) bool {
	if s.Client || s.Linked || s.Anonymized || s.FinanceObligationLive || s.ClientFundOutstanding {
		return true
	}

	return s.FinanceRetentionUntil != nil && today.Before(*s.FinanceRetentionUntil)
}

// Sweep runs retention erasure and conflict-record purges across all firms.
func Sweep(ctx context.Context, today date.Date) (int64, error) {
	var changed int64
	err := db.Transaction(db.Outside(ctx), func(lockCtx context.Context) error {
		acquired, err := db.SelectOne[bool](lockCtx, "SELECT pg_try_advisory_xact_lock(?)", sweepLockKey)
		if err != nil || !acquired {
			return err
		}
		var sweepErr error
		changed, sweepErr = sweepAllFirms(lockCtx, today)

		return sweepErr
	})

	return changed, err
}

func sweepAllFirms(ctx context.Context, today date.Date) (int64, error) {
	firms, err := db.Select[int64](ctx, "SELECT id FROM firms ORDER BY id")
	if err != nil {
		return 0, err
	}
	var changed int64
	for _, firmID := range firms {
		n, err := SweepFirm(ctx, firmID, today)
		if err != nil {
			return changed, err
		}
		changed += n
	}

	return changed, nil
}

// SweepFirm processes due contacts and expired conflict records for one firm.
func SweepFirm(ctx context.Context, firmID int64, today date.Date) (int64, error) {
	var changed int64
	var cursor int64
	for {
		ids, err := db.Select[int64](ctx,
			"SELECT id FROM contacts WHERE firm_id = ? AND id > ? AND anonymized_at IS NULL ORDER BY id LIMIT 100",
			firmID, cursor)
		if err != nil || len(ids) == 0 {
			break
		}
		cursor = ids[len(ids)-1]
		n, err := sweepBatch(ctx, firmID, ids, today)
		if err != nil {
			return changed, err
		}
		changed += n
	}

	return changed, purgeExpiredConflicts(ctx, firmID, today)
}

func sweepBatch(ctx context.Context, firmID int64, ids []int64, today date.Date) (int64, error) {
	var changed int64
	for _, contactID := range ids {
		due, err := ForContact(ctx, firmID, contactID)
		if err != nil {
			return changed, err
		}
		if due == nil || today.Before(due.On) {
			continue
		}
		n, err := sweepOneContact(ctx, firmID, contactID, today)
		if err != nil {
			return changed, err
		}
		changed += n
	}

	return changed, nil
}

func sweepOneContact(ctx context.Context, firmID, contactID int64, today date.Date) (int64, error) {
	var count int64
	err := db.Transaction(ctx, func(txCtx context.Context) error {
		var txErr error
		count, txErr = sweepLockedContact(txCtx, firmID, contactID, today)

		return txErr
	})

	return count, err
}

func sweepLockedContact(ctx context.Context, firmID, contactID int64, today date.Date) (int64, error) {
	ok, err := lockContact(ctx, firmID, contactID)
	if err != nil || !ok {
		return 0, err
	}
	casesOK, err := lockLinkedCases(ctx, firmID, contactID)
	if err != nil || !casesOK {
		return 0, err
	}
	due, err := ForContact(ctx, firmID, contactID)
	if err != nil || due == nil || today.Before(due.On) {
		return 0, err
	}

	return 1, runAndCleanErasure(ctx, firmID, contactID, today, due.Basis, nil)
}

func purgeExpiredConflicts(ctx context.Context, firmID int64, today date.Date) error {
	return db.Transaction(ctx, func(txCtx context.Context) error {
		prev, err := setSetting(txCtx, "actaz.crm_erasure", "on")
		if err != nil {
			return err
		}
		defer func() { _, _ = setSetting(txCtx, "actaz.crm_erasure", prev) }()
		_, err = db.Exec(txCtx,
			"DELETE FROM crm_conflict_records WHERE firm_id = ? AND kind = 'ex_lead' AND purge_on <= ?",
			firmID, today)

		return err
	})
}

func lockContact(ctx context.Context, firmID, contactID int64) (bool, error) {
	if err := crmfunnel.LockFunnel(ctx, firmID); err != nil {
		return false, err
	}
	_, err := db.SelectOne[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, contactID)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}

	return err == nil, err
}

func lockLinkedCases(ctx context.Context, firmID, contactID int64) (bool, error) {
	return db.SelectOne[bool](ctx,
		`SELECT count(*) = (SELECT count(*) FROM legal_cases WHERE firm_id = ? AND contact_id = ?)
		 FROM (SELECT id FROM legal_cases WHERE firm_id = ? AND contact_id = ? ORDER BY id FOR SHARE SKIP LOCKED) locked`,
		firmID, contactID, firmID, contactID)
}

func processErasure(ctx context.Context, firmID, contactID int64, today date.Date, basis string, actorID *int64) ([]string, error) {
	prev, err := setSetting(ctx, "actaz.crm_erasure", "on")
	if err != nil {
		return nil, err
	}
	defer func() { _, _ = setSetting(ctx, "actaz.crm_erasure", prev) }()
	if err := lockErasureRows(ctx, firmID, contactID); err != nil {
		return nil, err
	}

	return executeErasureSteps(ctx, firmID, contactID, today, basis, actorID)
}

func executeErasureSteps(ctx context.Context, firmID, contactID int64, today date.Date, basis string, actorID *int64) ([]string, error) {
	client := basis == "client_closed"
	kept, err := recordConflictEvidence(ctx, firmID, contactID, today, client)
	if err != nil {
		return nil, err
	}
	if err := rollUpOpportunities(ctx, firmID, contactID, basis); err != nil {
		return nil, err
	}
	paths, err := scrubContactDependents(ctx, firmID, contactID, client)
	if err != nil {
		return nil, err
	}
	action, err := finalizeContact(ctx, firmID, contactID, client)
	if err != nil {
		return nil, err
	}

	return paths, auditRetention(ctx, firmID, contactID, actorID, action, basis, kept)
}

func lockErasureRows(ctx context.Context, firmID, contactID int64) error {
	for _, q := range []string{
		`SELECT m.id FROM firm_user m WHERE m.firm_id = ? AND EXISTS (
			SELECT 1 FROM opportunities o WHERE o.firm_id = m.firm_id AND o.contact_id = ? AND o.responsible_member_id = m.id
		 ) ORDER BY m.id FOR UPDATE`,
		"SELECT id FROM opportunities WHERE firm_id = ? AND contact_id = ? ORDER BY id FOR UPDATE",
		"SELECT id FROM follow_ups WHERE firm_id = ? AND contact_id = ? ORDER BY id FOR UPDATE",
	} {
		if _, err := db.Select[int64](ctx, q, firmID, contactID); err != nil {
			return err
		}
	}

	return nil
}

func recordConflictEvidence(ctx context.Context, firmID, contactID int64, today date.Date, client bool) (bool, error) {
	if client {
		return keepClientConflict(ctx, firmID, contactID, today)
	}

	return keepLeadConflict(ctx, firmID, contactID, today)
}

func rollUpOpportunities(ctx context.Context, firmID, contactID int64, basis string) error {
	lossReason := "outro"
	if basis == "no_reply" {
		lossReason = "sem_retorno"
	}
	if _, err := db.Exec(ctx,
		`UPDATE opportunities o SET status = 'lost', stage_id = s.id, lost_at = now(), loss_reason = ?
		 FROM funnel_stages s WHERE s.firm_id = ? AND s.kind = 'lost'
		   AND o.firm_id = s.firm_id AND o.contact_id = ? AND o.status = 'open'`,
		lossReason, firmID, contactID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, aggregateUpsertSQL, firmID, contactID)

	return err
}

const aggregateUpsertSQL = `INSERT INTO crm_funnel_aggregates
	(firm_id, period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id, count)
	SELECT o.firm_id, date_trunc('month', o.created_at AT TIME ZONE 'America/Sao_Paulo')::date,
	       o.practice_area, c.source, o.status, o.loss_reason, o.responsible_member_id, count(*)
	FROM opportunities o JOIN contacts c ON c.firm_id = o.firm_id AND c.id = o.contact_id
	WHERE o.firm_id = ? AND o.contact_id = ?
	GROUP BY 1, 2, 3, 4, 5, 6, 7
	ON CONFLICT (firm_id, period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id)
	DO UPDATE SET count = crm_funnel_aggregates.count + EXCLUDED.count`

func finalizeContact(ctx context.Context, firmID, contactID int64, client bool) (string, error) {
	if client {
		_, err := db.Exec(ctx,
			`UPDATE contacts SET name = 'Cliente anonimizado', email = NULL, phone = NULL, subject = NULL,
			 description = NULL, privacy_acknowledged_at = NULL, legal_basis = NULL,
			 anonymized_at = now() AT TIME ZONE 'UTC', updated_at = now() AT TIME ZONE 'UTC'
			 WHERE firm_id = ? AND id = ?`, firmID, contactID)

		return "crm.contact.anonymized", err
	}
	_, err := db.Exec(ctx, "DELETE FROM contacts WHERE firm_id = ? AND id = ?", firmID, contactID)

	return "crm.contact.erased", err
}

func auditRetention(ctx context.Context, firmID, contactID int64, actorID *int64, action, basis string, kept bool) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: actorID, Action: action,
		SubjectType: "contact", SubjectID: &contactID,
		Metadata: map[string]any{"basis": basis, "conflict_record_kept": kept},
	})

	return err
}

func setSetting(ctx context.Context, key, val string) (string, error) {
	prev, err := db.SelectOne[*string](ctx, "SELECT current_setting(?, true)", key)
	if err != nil {
		return "", err
	}
	if _, err := db.Exec(ctx, "SELECT set_config(?, ?, true)", key, val); err != nil {
		return "", err
	}
	if prev == nil {
		return "", nil
	}

	return *prev, nil
}
