package crmfollowups

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// SweepLockKey is the PostgreSQL advisory lock key reserved for the hourly
// follow-up sweep (#36, ADR 0024).
const SweepLockKey int64 = 0x4143_5441_5a00_0036

// SweepReport summarizes one sweep run for logs and tests.
type SweepReport struct {
	Due       int
	Cancelled int
}

type staleRow struct {
	ID     int64  `db:"id"`
	Reason string `db:"reason"`
}

type markedDueRow struct {
	AssistantMembershipID *int64 `db:"assistant_membership_id"`
	ID                    int64  `db:"id"`
	OpportunityID         int64  `db:"opportunity_id"`
	ContactID             int64  `db:"contact_id"`
	Sequence              int    `db:"sequence"`
	ResponsibleMemberID   *int64 `db:"responsible_member_id"`
}

const staleFollowUpsSQL = `SELECT follow_up.id,
		CASE WHEN opportunity.status = 'lost' THEN ?
		     WHEN opportunity.status = 'won' THEN ?
		     WHEN EXISTS (
		         SELECT 1 FROM legal_cases AS matter
		         WHERE matter.firm_id = follow_up.firm_id AND matter.contact_id = follow_up.contact_id
		     ) THEN ?
		     ELSE ? END AS reason
	FROM follow_ups AS follow_up
	JOIN opportunities AS opportunity
		ON opportunity.firm_id = follow_up.firm_id AND opportunity.id = follow_up.opportunity_id
	WHERE follow_up.firm_id = ? AND follow_up.status IN ('pending', 'due')
		AND (opportunity.status <> 'open' OR EXISTS (
			SELECT 1 FROM contact_interactions AS reply
			WHERE reply.firm_id = follow_up.firm_id AND reply.contact_id = follow_up.contact_id
				AND reply.direction = 'entrada' AND reply.corrects_interaction_id IS NULL
		) OR EXISTS (
			SELECT 1 FROM legal_cases AS matter
			WHERE matter.firm_id = follow_up.firm_id AND matter.contact_id = follow_up.contact_id
		))
	ORDER BY follow_up.id`

const markDueSQL = `UPDATE follow_ups AS follow_up
	SET status = 'due', reminded_at = ?, updated_at = ?
	FROM opportunities AS opportunity
	WHERE follow_up.firm_id = ? AND follow_up.id = ?
		AND follow_up.status = 'pending' AND follow_up.due_on <= ?
		AND opportunity.firm_id = follow_up.firm_id AND opportunity.id = follow_up.opportunity_id
		AND opportunity.status = 'open'
		AND NOT EXISTS (
			SELECT 1 FROM contact_interactions AS reply
			WHERE reply.firm_id = follow_up.firm_id AND reply.contact_id = follow_up.contact_id
				AND reply.direction = 'entrada' AND reply.corrects_interaction_id IS NULL
		)
		AND NOT EXISTS (
			SELECT 1 FROM legal_cases AS matter
			WHERE matter.firm_id = follow_up.firm_id AND matter.contact_id = follow_up.contact_id
		)
	RETURNING follow_up.id, follow_up.opportunity_id, follow_up.contact_id, follow_up.sequence,
		follow_up.responsible_member_id, opportunity.assistant_membership_id`

// Sweep marks pending follow-ups due on or before today (America/Sao_Paulo) as
// due and cancels stale ones whose triggering event was missed.
func Sweep(ctx context.Context, now time.Time) (SweepReport, error) {
	var report SweepReport
	err := db.Transaction(db.Outside(ctx), func(lockCtx context.Context) error {
		acquired, err := db.SelectOne[bool](lockCtx, "SELECT pg_try_advisory_xact_lock(?)", SweepLockKey)
		if err != nil || !acquired {
			return err
		}
		firms, err := db.Select[int64](lockCtx, "SELECT id FROM firms ORDER BY id")
		if err != nil {
			return err
		}
		return sweepFirms(lockCtx, firms, now, &report)
	})

	return report, err
}

func sweepFirms(ctx context.Context, firms []int64, now time.Time, report *SweepReport) error {
	for _, firmID := range firms {
		if err := sweepFirm(ctx, firmID, now, report); err != nil {
			return err
		}
	}

	return nil
}

func sweepFirm(ctx context.Context, firmID int64, now time.Time, report *SweepReport) error {
	if err := cancelStaleFollowUps(ctx, firmID, report); err != nil {
		return err
	}
	today := date.Of(now.In(zone.Location))
	candidates, err := db.Select[int64](ctx,
		"SELECT id FROM follow_ups WHERE firm_id = ? AND status = 'pending' AND due_on <= ? ORDER BY id",
		firmID, today)
	if err != nil || len(candidates) == 0 {
		return err
	}
	admins, err := firmAdminMembers(ctx, firmID)
	if err != nil {
		return err
	}

	return markCandidatesDue(ctx, firmID, candidates, today, now, admins, report)
}

func cancelStaleFollowUps(ctx context.Context, firmID int64, report *SweepReport) error {
	stale, err := db.Select[staleRow](ctx, staleFollowUpsSQL, CancelLost, CancelWon, CancelCaseOpened, CancelReplied, firmID)
	if err != nil {
		return err
	}
	for _, row := range stale {
		var n int
		if err := db.Transaction(ctx, func(txCtx context.Context) error {
			var cancelErr error
			n, cancelErr = CancelOpen(txCtx, firmID, Scope{FollowUpID: row.ID}, row.Reason, nil)
			return cancelErr
		}); err != nil {
			return err
		}
		report.Cancelled += n
	}

	return nil
}

func firmAdminMembers(ctx context.Context, firmID int64) ([]int64, error) {
	return db.Select[int64](ctx, `SELECT member.id FROM firm_user AS member
		JOIN profiles ON profiles.id = member.profile_id
		WHERE member.firm_id = ? AND member.active AND profiles.name = ?
		ORDER BY member.id`, firmID, models.ProfileAdministrator)
}

func markCandidatesDue(ctx context.Context, firmID int64, candidates []int64, today date.Date, now time.Time, admins []int64, report *SweepReport) error {
	for _, id := range candidates {
		var marked bool
		if err := db.Transaction(ctx, func(txCtx context.Context) error {
			var markErr error
			marked, markErr = markDue(txCtx, firmID, id, today, now, admins)
			return markErr
		}); err != nil {
			return err
		}
		if marked {
			report.Due++
		}
	}

	return nil
}

func markDue(ctx context.Context, firmID, id int64, today date.Date, now time.Time, admins []int64) (bool, error) {
	row, err := db.SelectOne[markedDueRow](ctx, markDueSQL, now, now, firmID, id, today)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, Action: "follow_up.due", SubjectType: SubjectType, SubjectID: &row.ID,
		Metadata: map[string]any{
			"opportunity_id": row.OpportunityID, "contact_id": row.ContactID,
			"sequence": row.Sequence, "recipient_member_ids": recipientsFor(row, admins),
		},
	})

	return err == nil, err
}

func recipientsFor(row markedDueRow, admins []int64) []int64 {
	if row.ResponsibleMemberID == nil {
		if admins == nil {
			return []int64{}
		}
		return admins
	}
	out := []int64{*row.ResponsibleMemberID}
	if row.AssistantMembershipID != nil {
		out = append(out, *row.AssistantMembershipID)
	}

	return out
}
