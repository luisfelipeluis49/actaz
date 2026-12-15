package obligations

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"slices"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// SweepReport summarizes one daily obligation sweep run.
type SweepReport struct {
	Claimed  uint32
	Notified uint32
}

type dueRow struct {
	ID                int64     `db:"id"`
	Kind              string    `db:"kind"`
	DueOn             date.Date `db:"due_on"`
	LeadDays          string    `db:"lead_days"`
	ResponsibleUserID *int64    `db:"responsible_user_id"`
	LegalCaseID       *int64    `db:"legal_case_id"`
	VaultDocumentID   *int64    `db:"vault_document_id"`
}

type recipients struct {
	users  []int64
	admins []int64
}

// Sweep creates due alerts for every firm, claiming each (obligation, due_on, slot) once.
func Sweep(ctx context.Context, now time.Time) (SweepReport, error) {
	var report SweepReport
	err := db.Transaction(db.Outside(ctx), func(lockCtx context.Context) error {
		return sweepWithLock(lockCtx, now, &report)
	})

	return report, err
}

func sweepWithLock(ctx context.Context, now time.Time, report *SweepReport) error {
	acquired, err := db.SelectOne[bool](ctx, "SELECT pg_try_advisory_xact_lock(?)", SweepLockKey)
	if err != nil || !acquired {
		return err
	}
	firms, err := db.Select[int64](ctx, "SELECT id FROM firms ORDER BY id")
	if err != nil {
		return err
	}
	today := date.Of(now.In(zone.Location))
	for _, firmID := range firms {
		if err := sweepFirm(ctx, firmID, today, report); err != nil {
			return err
		}
	}

	return nil
}

func sweepFirm(ctx context.Context, firmID int64, today date.Date, report *SweepReport) error {
	horizon := today.AddDays(int(MaxLeadDays))
	candidates, err := db.Select[int64](ctx, `SELECT id FROM document_obligations
		WHERE firm_id = ? AND status = 'aberta' AND due_on <= ?
			AND (snoozed_until IS NULL OR snoozed_until <= ?)
		ORDER BY id`, firmID, horizon, today)
	if err != nil {
		return err
	}
	for _, id := range candidates {
		if err := sweepCandidate(ctx, firmID, id, today, report); err != nil {
			return err
		}
	}

	return nil
}

func sweepCandidate(ctx context.Context, firmID, id int64, today date.Date, report *SweepReport) error {
	return db.Transaction(ctx, func(txCtx context.Context) error {
		claimed, notified, err := processObligation(txCtx, firmID, id, today)
		if err != nil {
			return err
		}
		if claimed {
			report.Claimed++
		}
		report.Notified += notified

		return nil
	})
}

func processObligation(ctx context.Context, firmID, id int64, today date.Date) (bool, uint32, error) {
	row, ok, err := lockDueRow(ctx, firmID, id, today)
	if err != nil || !ok {
		return false, 0, err
	}
	leads, _ := ParseLeadDays(row.LeadDays)
	slot := AlertSlot(row.DueOn, today, leads)
	if slot == nil {
		return false, 0, nil
	}
	claimed, err := claimAlertSlot(ctx, firmID, id, row.DueOn, *slot)
	if err != nil || !claimed {
		return false, 0, err
	}
	notified, err := sendAlertNotifications(ctx, firmID, row, today, *slot)

	return true, notified, err
}

func lockDueRow(ctx context.Context, firmID, id int64, today date.Date) (dueRow, bool, error) {
	row, err := db.SelectOne[dueRow](ctx, `SELECT id, kind, due_on, lead_days, responsible_user_id,
		legal_case_id, vault_document_id
		FROM document_obligations
		WHERE firm_id = ? AND id = ? AND status = 'aberta' AND (snoozed_until IS NULL OR snoozed_until <= ?)
		FOR UPDATE`, firmID, id, today)
	if errors.Is(err, sql.ErrNoRows) {
		return dueRow{}, false, nil
	}

	return row, err == nil, err
}

func claimAlertSlot(ctx context.Context, firmID, id int64, dueOn date.Date, slot int64) (bool, error) {
	_, err := db.SelectOne[int64](ctx, `INSERT INTO document_obligation_alerts
		(firm_id, obligation_id, due_on, slot) VALUES (?, ?, ?, ?)
		ON CONFLICT (firm_id, obligation_id, due_on, slot) DO NOTHING RETURNING id`,
		firmID, id, dueOn, slot)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}

	return err == nil, err
}

func sendAlertNotifications(ctx context.Context, firmID int64, row dueRow, today date.Date, slot int64) (uint32, error) {
	rec, err := recipientsFor(ctx, firmID, row)
	if err != nil {
		return 0, err
	}
	body := AlertBody(DaysBetween(today, row.DueOn), row.DueOn)
	link := fmt.Sprintf("/erp/juridico/vencimentos?obligation=%d", row.ID)
	notified, err := insertAlerts(ctx, firmID, rec.users, "Vencimento: "+KindLabel(row.Kind), body, link)
	if err != nil {
		return 0, err
	}
	if _, err := db.Exec(ctx, `UPDATE document_obligation_alerts SET recipient_count = ?
		WHERE firm_id = ? AND obligation_id = ? AND due_on = ? AND slot = ?`,
		notified, firmID, row.ID, row.DueOn, slot); err != nil {
		return 0, err
	}
	adminCount, err := insertAlerts(ctx, firmID, rec.admins, "Vencimento sem responsável ativo: "+KindLabel(row.Kind), body, link)

	return notified + adminCount, err
}

func insertAlerts(ctx context.Context, firmID int64, userIDs []int64, title, body, link string) (uint32, error) {
	var count uint32
	for _, userID := range userIDs {
		_, err := db.Exec(ctx, `INSERT INTO in_app_notifications (firm_id, user_id, kind, title, body, link_url)
			VALUES (?, ?, ?, ?, ?, ?)`, firmID, userID, NotificationKind, title, body, link)
		if err != nil {
			return 0, err
		}
		count++
	}

	return count, nil
}

func recipientsFor(ctx context.Context, firmID int64, row dueRow) (recipients, error) {
	candidates, gone, err := candidateRecipients(ctx, firmID, row)
	if err != nil {
		return recipients{}, err
	}
	users, err := filterVisibleRecipients(ctx, firmID, candidates, row, nil)
	if err != nil {
		return recipients{}, err
	}
	var admins []int64
	if gone {
		admins, err = fallbackAdminRecipients(ctx, firmID, row, users)
	}

	return recipients{users: users, admins: admins}, err
}

func candidateRecipients(ctx context.Context, firmID int64, row dueRow) ([]int64, bool, error) {
	candidates, gone, err := activeResponsible(ctx, firmID, row.ResponsibleUserID)
	if err != nil {
		return nil, false, err
	}
	if row.LegalCaseID != nil {
		team, err := caseTeamIDs(ctx, firmID, *row.LegalCaseID)
		if err != nil {
			return nil, false, err
		}
		candidates = append(candidates, team...)
	}

	return dedupSorted(candidates), gone, nil
}

func activeResponsible(ctx context.Context, firmID int64, userID *int64) ([]int64, bool, error) {
	if userID == nil {
		return nil, true, nil
	}
	ok, err := IsActiveMember(ctx, firmID, *userID)
	if err != nil || !ok {
		return nil, true, err
	}

	return []int64{*userID}, false, nil
}

func caseTeamIDs(ctx context.Context, firmID, caseID int64) ([]int64, error) {
	return db.Select[int64](ctx, `SELECT user_id FROM case_members WHERE firm_id = ? AND legal_case_id = ?
		UNION SELECT responsible_user_id FROM legal_cases
		WHERE firm_id = ? AND id = ? AND responsible_user_id IS NOT NULL`,
		firmID, caseID, firmID, caseID)
}

func dedupSorted(ids []int64) []int64 {
	slices.Sort(ids)

	return slices.Compact(ids)
}

func filterVisibleRecipients(ctx context.Context, firmID int64, ids []int64, row dueRow, exclude []int64) ([]int64, error) {
	var out []int64
	for _, userID := range ids {
		if slices.Contains(exclude, userID) {
			continue
		}
		ok, err := canSeeRow(ctx, firmID, userID, row)
		if err != nil {
			return nil, err
		}
		if ok {
			out = append(out, userID)
		}
	}

	return out, nil
}

func fallbackAdminRecipients(ctx context.Context, firmID int64, row dueRow, exclude []int64) ([]int64, error) {
	adminIDs, err := db.Select[int64](ctx, `SELECT member.user_id FROM firm_user AS member
		JOIN profiles ON profiles.id = member.profile_id
		WHERE member.firm_id = ? AND member.active AND member.status = 'ativo'
			AND member.removed_at IS NULL AND profiles.name = 'Administrator'
		ORDER BY member.user_id`, firmID)
	if err != nil {
		return nil, err
	}

	return filterVisibleRecipients(ctx, firmID, adminIDs, row, exclude)
}

func canSeeRow(ctx context.Context, firmID, userID int64, row dueRow) (bool, error) {
	member, err := tenancy.Resolve(ctx, userID, firmID)
	if err != nil || member == nil {
		return false, err
	}
	memberCtx := tenancy.With(ctx, member)
	if row.LegalCaseID != nil {
		viewer, _ := legalcase.ViewerOf(memberCtx)
		ok, err := viewer.CanViewCase(memberCtx, *row.LegalCaseID)
		if err != nil || !ok {
			return false, err
		}
	}
	if row.VaultDocumentID != nil {
		return DocumentVisibleTo(memberCtx, firmID, *row.VaultDocumentID)
	}

	return true, nil
}
