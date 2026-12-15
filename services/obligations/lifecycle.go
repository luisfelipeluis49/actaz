package obligations

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"unicode/utf8"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// Closing represents a terminal status transition for an open obligation.
type Closing string

const (
	ClosingCumprida  Closing = models.ObligationStatusCumprida
	ClosingRenovada  Closing = models.ObligationStatusRenovada
	ClosingCancelada Closing = models.ObligationStatusCancelada
)

type lockedRow struct {
	Status                 string     `db:"status"`
	Revision               int64      `db:"revision"`
	SeriesStartOn          date.Date  `db:"series_start_on"`
	OccurrenceIndex        int32      `db:"occurrence_index"`
	RecurrenceKind         string     `db:"recurrence_kind"`
	RecurrenceIntervalDays *int32     `db:"recurrence_interval_days"`
	RecurrenceEndsOn       *date.Date `db:"recurrence_ends_on"`
	SnoozeCount            int32      `db:"snooze_count"`
}

func lockObligation(ctx context.Context, firmID, id int64) (lockedRow, error) {
	row, err := db.SelectOne[lockedRow](ctx, `SELECT status, revision, series_start_on, occurrence_index,
		recurrence_kind, recurrence_interval_days, recurrence_ends_on, snooze_count
		FROM document_obligations WHERE firm_id = ? AND id = ? FOR UPDATE`, firmID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedRow{}, httperr.NotFound()
	}

	return row, err
}

func checkLocked(row lockedRow, expectedRev int64) error {
	if row.Revision != expectedRev {
		return conflictError("Este vencimento foi alterado em outra aba. Recarregue a página e tente novamente.")
	}
	if row.Status != models.ObligationStatusAberta {
		return conflictError("Este vencimento já foi encerrado.")
	}

	return nil
}

func trimOptional(s *string) *string {
	if s == nil {
		return nil
	}
	t := strings.TrimSpace(*s)
	if t == "" {
		return nil
	}

	return &t
}

// Close transitions an open obligation to cumprida, renovada, or cancelada under row lock.
func Close(ctx context.Context, firmID, actorID, id, rev int64, closing Closing, reason *string, nextDue *date.Date) (*int64, error) {
	trimmed := trimOptional(reason)
	if closing == ClosingCancelada && trimmed == nil {
		return nil, httperr.Field("reason", "Informe o motivo do cancelamento.")
	}
	var newID *int64
	err := db.Transaction(ctx, func(txCtx context.Context) error {
		var txErr error
		newID, txErr = closeInTx(txCtx, firmID, actorID, id, rev, closing, trimmed, nextDue)
		return txErr
	})

	return newID, err
}

func closeInTx(ctx context.Context, firmID, actorID, id, rev int64, closing Closing, reason *string, nextDue *date.Date) (*int64, error) {
	row, err := lockObligation(ctx, firmID, id)
	if err != nil {
		return nil, err
	}
	if err := checkLocked(row, rev); err != nil {
		return nil, err
	}
	if err := markClosed(ctx, firmID, actorID, id, string(closing), reason); err != nil {
		return nil, err
	}
	if closing != ClosingRenovada {
		return nil, nil
	}
	created, err := createRenewalSuccessor(ctx, firmID, actorID, id, row, nextDue)

	return &created, err
}

func markClosed(ctx context.Context, firmID, actorID, id int64, status string, reason *string) error {
	_, err := db.Exec(ctx, `UPDATE document_obligations
		SET status = ?, closed_at = NOW(), closed_by_user_id = ?, updated_by_user_id = ?,
			revision = revision + 1, updated_at = NOW()
		WHERE firm_id = ? AND id = ?`, status, actorID, actorID, firmID, id)
	if err != nil {
		return err
	}
	from := models.ObligationStatusAberta
	if err := logEvent(ctx, firmID, id, status, &from, &status, actorID, reason); err != nil {
		return err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "document_obligation." + status,
		SubjectType: SubjectType, SubjectID: &id, Metadata: map[string]any{"to_status": status},
	})

	return err
}

func createRenewalSuccessor(ctx context.Context, firmID, actorID, id int64, row lockedRow, nextDue *date.Date) (int64, error) {
	seriesStart, index, due, ok := successorOf(row, nextDue)
	if !ok {
		return 0, httperr.Field("next_due_on", "Informe a nova data de vencimento.")
	}
	newID, err := db.SelectOne[int64](ctx, insertSuccessorSQL,
		due, seriesStart, index, models.ObligationStatusAberta, actorID, actorID, firmID, id)
	if err != nil {
		return 0, err
	}

	return newID, recordRenewalEvents(ctx, firmID, actorID, id, newID)
}

const insertSuccessorSQL = `INSERT INTO document_obligations
	(firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id, vault_document_id,
	 due_on, series_start_on, occurrence_index, recurrence_kind, recurrence_interval_days,
	 recurrence_ends_on, lead_days, responsible_user_id, status, renewed_from_id,
	 created_by_user_id, updated_by_user_id)
	SELECT firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id,
		vault_document_id, ?, ?, ?, recurrence_kind, recurrence_interval_days,
		recurrence_ends_on, lead_days, responsible_user_id, ?, id, ?, ?
	FROM document_obligations WHERE firm_id = ? AND id = ? RETURNING id`

func recordRenewalEvents(ctx context.Context, firmID, actorID, id, newID int64) error {
	openStatus := models.ObligationStatusAberta
	if err := logEvent(ctx, firmID, newID, "created", nil, &openStatus, actorID, nil); err != nil {
		return err
	}
	renStatus := models.ObligationStatusRenovada
	if err := logEvent(ctx, firmID, id, "renewed_to", &renStatus, &renStatus, actorID, nil); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "document_obligation.renewed",
		SubjectType: SubjectType, SubjectID: &newID, Metadata: map[string]any{"renewed_from_id": id},
	})

	return err
}

func successorOf(row lockedRow, nextDue *date.Date) (date.Date, int32, date.Date, bool) {
	if row.RecurrenceKind == models.RecurrenceNone {
		if nextDue == nil {
			return date.Date{}, 0, date.Date{}, false
		}
		return *nextDue, 0, *nextDue, true
	}
	index := row.OccurrenceIndex + 1
	due := OccurrenceDueOn(row.SeriesStartOn, row.RecurrenceKind, row.RecurrenceIntervalDays, index, row.RecurrenceEndsOn)
	if due == nil {
		return date.Date{}, 0, date.Date{}, false
	}

	return row.SeriesStartOn, index, *due, true
}

// Snooze defers alerts for an open obligation until `until` (1..14 days, max 3 snoozes).
func Snooze(ctx context.Context, firmID, actorID, id, rev int64, until date.Date, reason string) error {
	trimmed := strings.TrimSpace(reason)
	if trimmed == "" || utf8.RuneCountInString(trimmed) > 255 {
		return httperr.Field("reason", "Informe o motivo do adiamento, com até 255 caracteres.")
	}
	today := date.TodayIn(ctx, zone.Location)
	if !until.After(today) || until.After(today.AddDays(models.MaxSnoozeDays)) {
		return httperr.Field("snoozed_until", "O adiamento deve ser de 1 a 14 dias.")
	}

	return db.Transaction(ctx, func(txCtx context.Context) error {
		return applySnooze(txCtx, firmID, actorID, id, rev, until, trimmed)
	})
}

func applySnooze(ctx context.Context, firmID, actorID, id, rev int64, until date.Date, reason string) error {
	row, err := lockObligation(ctx, firmID, id)
	if err != nil {
		return err
	}
	if err := checkLocked(row, rev); err != nil {
		return err
	}
	if row.SnoozeCount >= models.MaxSnoozes {
		return httperr.Field("snoozed_until", "Este vencimento já foi adiado o número máximo de vezes.")
	}
	if _, err := db.Exec(ctx, `UPDATE document_obligations
		SET snoozed_until = ?, snooze_count = snooze_count + 1, updated_by_user_id = ?,
			revision = revision + 1, updated_at = NOW()
		WHERE firm_id = ? AND id = ?`, until, actorID, firmID, id); err != nil {
		return err
	}

	return recordSnoozeAudit(ctx, firmID, actorID, id, until, reason)
}

func recordSnoozeAudit(ctx context.Context, firmID, actorID, id int64, until date.Date, reason string) error {
	if err := logEvent(ctx, firmID, id, "snoozed", nil, nil, actorID, &reason); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "document_obligation.snoozed",
		SubjectType: SubjectType, SubjectID: &id, Metadata: map[string]any{"snoozed_until": until.String()},
	})

	return err
}

// Reassign moves responsibility to another active member of firmID.
func Reassign(ctx context.Context, firmID, actorID, id, rev, responsibleID int64) error {
	ok, err := IsActiveMember(ctx, firmID, responsibleID)
	if err != nil {
		return err
	}
	if !ok {
		return httperr.Field("responsible_user_id", "Escolha um membro ativo do escritório.")
	}

	return db.Transaction(ctx, func(txCtx context.Context) error {
		return applyReassign(txCtx, firmID, actorID, id, rev, responsibleID)
	})
}

func applyReassign(ctx context.Context, firmID, actorID, id, rev, responsibleID int64) error {
	row, err := lockObligation(ctx, firmID, id)
	if err != nil {
		return err
	}
	if err := checkLocked(row, rev); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, `UPDATE document_obligations
		SET responsible_user_id = ?, updated_by_user_id = ?, revision = revision + 1, updated_at = NOW()
		WHERE firm_id = ? AND id = ?`, responsibleID, actorID, firmID, id); err != nil {
		return err
	}

	return recordReassignAudit(ctx, firmID, actorID, id, responsibleID)
}

func recordReassignAudit(ctx context.Context, firmID, actorID, id, responsibleID int64) error {
	if err := logEvent(ctx, firmID, id, "reassigned", nil, nil, actorID, nil); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "document_obligation.reassigned",
		SubjectType: SubjectType, SubjectID: &id, Metadata: map[string]any{"responsible_user_id": responsibleID},
	})

	return err
}
