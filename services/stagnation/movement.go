// Package stagnation is the daily sweep of "processos parados" (#31, #106):
// what counts as movement of a case, and the job that opens, refreshes and
// resolves alerts. Behaviour spec: docs/domain/stagnation-alerts.md.
package stagnation

import (
	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// StallPeriodsAction is logged when a case's statutory stall fields change.
// Recording a milestone or a pending act is bookkeeping, not movement of the
// case, and must not reset the Art. 485 II count.
const StallPeriodsAction = "legal_case.stall_periods_updated"

// caseSubject is activity_log.subject_type of rows about a case.
const caseSubject = "LegalCase"

// movementSQL is the one definition of movement (#31): the latest São Paulo
// date among a publication's availability date; a deadline created, completed
// or cancelled; a task or appointment created or completed (an appointment
// counts once it has ended); a hearing created, updated or held; an expert
// examination created, updated or held; any activity_log row about the case
// except this module's own; and, as a floor, the case's own created_at.
// Moments after now are ignored. {firm} is the firm id parameter.
const movementSQL = `WITH p AS (SELECT ?::bigint AS firm, ?::timestamp AS now, ?::date AS today, ?::bigint AS case_id,
  ?::text AS own_actions, ?::text AS stall_action, ?::text AS case_type),
moments AS (
  SELECT id AS legal_case_id, created_at AS at FROM legal_cases WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, created_at FROM deadlines WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, completed_at FROM deadlines WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, cancelled_at FROM deadlines WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, created_at FROM tasks WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, completed_at FROM tasks WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, created_at FROM appointments WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, ends_at FROM appointments WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, created_at FROM hearings WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, updated_at FROM hearings WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, starts_at FROM hearings WHERE firm_id = (SELECT firm FROM p) AND status = 'held'
  UNION ALL SELECT legal_case_id, created_at FROM expert_examinations WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, updated_at FROM expert_examinations WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT legal_case_id, examination_at FROM expert_examinations WHERE firm_id = (SELECT firm FROM p)
  UNION ALL SELECT CASE WHEN subject_type = (SELECT case_type FROM p) THEN subject_id
                        ELSE (metadata->>'legal_case_id')::bigint END, created_at
  FROM activity_log
  WHERE firm_id = (SELECT firm FROM p)
    AND action NOT LIKE (SELECT own_actions FROM p) AND action <> (SELECT stall_action FROM p)
    AND ((subject_type = (SELECT case_type FROM p) AND subject_id IS NOT NULL)
         OR json_typeof(metadata->'legal_case_id') = 'number')
),
latest AS (
  SELECT legal_case_id, MAX(at) AS last_at FROM moments
  WHERE legal_case_id IS NOT NULL AND at IS NOT NULL AND at <= (SELECT now FROM p) GROUP BY legal_case_id
),
published AS (
  SELECT legal_case_id, MAX(availability_date) AS last_publication_on FROM publications
  WHERE firm_id = (SELECT firm FROM p) AND legal_case_id IS NOT NULL AND availability_date <= (SELECT today FROM p)
  GROUP BY legal_case_id
)
SELECT c.id AS legal_case_id, latest.last_at, published.last_publication_on
FROM legal_cases c
LEFT JOIN latest ON latest.legal_case_id = c.id
LEFT JOIN published ON published.legal_case_id = c.id
WHERE c.firm_id = (SELECT firm FROM p) AND ((SELECT case_id FROM p) IS NULL OR c.id = (SELECT case_id FROM p))`

type movementRow struct {
	LegalCaseID       int64      `db:"legal_case_id"`
	LastAt            *time.Time `db:"last_at"`
	LastPublicationOn *date.Date `db:"last_publication_on"`
}

// SaoPauloDate is the São Paulo calendar date of an instant: timestamps are
// stored in UTC, so 01:30Z on day D counts as day D-1.
func SaoPauloDate(at time.Time) date.Date { return date.Of(at.In(zone.Location)) }

// LastMovements returns the last movement of every case of the firm (any
// status), keyed by case id. It applies no user filter: callers that show the
// result to a member must go through the sealed-case helpers.
func LastMovements(ctx context.Context, firmID int64, now time.Time) (map[int64]date.Date, error) {
	return movements(ctx, firmID, nil, now)
}

// LastMovementOn is LastMovements for one case; nil when the case is not in the firm.
func LastMovementOn(ctx context.Context, firmID, caseID int64, now time.Time) (*date.Date, error) {
	found, err := movements(ctx, firmID, &caseID, now)
	if err != nil {
		return nil, err
	}
	if on, ok := found[caseID]; ok {
		return &on, nil
	}

	return nil, nil
}

func movements(ctx context.Context, firmID int64, caseID *int64, now time.Time) (map[int64]date.Date, error) {
	now = now.UTC()
	rows, err := db.Select[movementRow](ctx, movementSQL, firmID, now, SaoPauloDate(now), caseID,
		models.StagnationActivityPrefix+"%", StallPeriodsAction, caseSubject)
	if err != nil {
		return nil, err
	}
	found := make(map[int64]date.Date, len(rows))
	for _, row := range rows {
		if on, ok := latestOf(row); ok {
			found[row.LegalCaseID] = on
		}
	}

	return found, nil
}

// latestOf is the later of the timestamp-based and publication-based dates.
func latestOf(row movementRow) (date.Date, bool) {
	var best date.Date
	if row.LastAt != nil {
		best = SaoPauloDate(*row.LastAt)
	}
	if row.LastPublicationOn != nil && row.LastPublicationOn.After(best) {
		best = *row.LastPublicationOn
	}

	return best, !best.IsZero()
}
