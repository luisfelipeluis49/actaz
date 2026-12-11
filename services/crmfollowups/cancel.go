package crmfollowups

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// Cancel reasons stored in follow_ups.cancel_reason.
const (
	CancelReplied    = "replied"
	CancelLost       = "lost"
	CancelWon        = "won"
	CancelCaseOpened = "case_opened"
	CancelManual     = "manual"
	CancelMerged     = "merged"
)

// Scope selects the open follow-ups to cancel: exactly one field is set.
type Scope struct {
	OpportunityID int64
	ContactID     int64
	FollowUpID    int64
}

type cancelled struct {
	ID            int64 `db:"id"`
	OpportunityID int64 `db:"opportunity_id"`
	ContactID     int64 `db:"contact_id"`
	Sequence      int   `db:"sequence"`
}

const cancelSQL = `UPDATE follow_ups
	SET status = 'cancelled', cancel_reason = ?, cancelled_at = now(), cancelled_by_id = ?, updated_at = now()
	WHERE firm_id = ? AND status IN ('pending', 'due')
	  AND (?::bigint = 0 OR opportunity_id = ?)
	  AND (?::bigint = 0 OR contact_id = ?)
	  AND (?::bigint = 0 OR id = ?)
	RETURNING id, opportunity_id, contact_id, sequence`

// CancelOpen cancels the pending and due follow-ups in scope and logs each
// one. Callers run it in the transaction of the change that stops the
// reminders (a reply, an outcome, a case link). cancelled_by is set for manual
// cancellations only.
func CancelOpen(ctx context.Context, firmID int64, scope Scope, reason string, actor *int64) (int, error) {
	var by *int64
	if reason == CancelManual {
		by = actor
	}

	rows, err := db.Select[cancelled](ctx, cancelSQL, reason, by, firmID,
		scope.OpportunityID, scope.OpportunityID, scope.ContactID, scope.ContactID, scope.FollowUpID, scope.FollowUpID)
	if err != nil {
		return 0, err
	}

	for _, row := range rows {
		if err := logCancelled(ctx, firmID, row, reason, actor); err != nil {
			return 0, err
		}
	}

	return len(rows), nil
}

// logCancelled keeps the reason and the actor out of the audit entry of a case
// link, which may be sealed now or later.
func logCancelled(ctx context.Context, firmID int64, row cancelled, reason string, actor *int64) error {
	metadata := map[string]any{"opportunity_id": row.OpportunityID, "contact_id": row.ContactID, "sequence": row.Sequence}
	if reason == CancelCaseOpened {
		actor = nil
	} else {
		metadata["reason"] = reason
	}

	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: actor, Action: "follow_up.cancelled", SubjectType: SubjectType, SubjectID: &row.ID, Metadata: metadata,
	})

	return err
}
