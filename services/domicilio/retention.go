package domicilio

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/stallperiods"
)

const retentionYears = 5

// RetentionReport reports rows purged by PurgeRetention.
type RetentionReport struct {
	CommunicationsDeleted int64
	OpeningsDeleted       int64
}

// RetentionCutoff computes the anchor date cutoff 5 years before today (CC Art. 132).
func RetentionCutoff(today date.Date) date.Date {
	candidate := stallperiods.AddYears(today, -retentionYears)
	prev := stallperiods.AddDays(candidate, -1)
	if !stallperiods.AddYears(prev, retentionYears).Before(today) {
		return prev
	}

	return candidate
}

// PurgeRetention deletes Domicílio communications (and their append-only opening
// logs inside actaz.erasure) 5 years after the linked case was finally closed/archived
// or 5 years after an unlinked client's contract ended (#82 J6).
func PurgeRetention(ctx context.Context, today date.Date, caseID, firmID *int64) (RetentionReport, error) {
	cutoff := RetentionCutoff(today)
	var report RetentionReport
	err := db.Transaction(ctx, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
			return err
		}
		openings, err := purgeOpenings(ctx, cutoff, caseID, firmID)
		if err != nil {
			return err
		}
		comms, err := purgeCommunications(ctx, cutoff, caseID, firmID)
		report = RetentionReport{CommunicationsDeleted: comms, OpeningsDeleted: openings}

		return err
	})

	return report, err
}

const (
	purgeEligibilitySQL = `(
		(m.legal_case_id IS NOT NULL AND EXISTS (
			SELECT 1 FROM legal_cases c WHERE c.id = m.legal_case_id AND c.firm_id = m.firm_id
			  AND c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < ?
			  AND (?::bigint IS NULL OR (c.id = ? AND c.firm_id = ?))
		)) OR (m.legal_case_id IS NULL AND ?::bigint IS NULL AND EXISTS (
			SELECT 1 FROM domicilio_clients k WHERE k.id = m.domicilio_client_id AND k.firm_id = m.firm_id
			  AND k.contract_ended_on IS NOT NULL AND k.contract_ended_on < ?
		))
	)`
	purgeOpeningsSQL       = "DELETE FROM domicilio_openings o USING domicilio_communications m WHERE o.domicilio_communication_id = m.id AND o.firm_id = m.firm_id AND " + purgeEligibilitySQL
	purgeCommunicationsSQL = "DELETE FROM domicilio_communications m WHERE " + purgeEligibilitySQL
)

func purgeOpenings(ctx context.Context, cutoff date.Date, caseID, firmID *int64) (int64, error) {
	res, err := db.Exec(ctx, purgeOpeningsSQL, cutoff, caseID, caseID, firmID, caseID, cutoff)
	if err != nil {
		return 0, err
	}

	return res.RowsAffected()
}

func purgeCommunications(ctx context.Context, cutoff date.Date, caseID, firmID *int64) (int64, error) {
	res, err := db.Exec(ctx, purgeCommunicationsSQL, cutoff, caseID, caseID, firmID, caseID, cutoff)
	if err != nil {
		return 0, err
	}

	return res.RowsAffected()
}
