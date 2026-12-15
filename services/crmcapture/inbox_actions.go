package crmcapture

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// AssignEntry assigns (or unassigns) an inbox entry with optimistic revision locking.
func AssignEntry(ctx context.Context, firmID, entryID, actorUserID int64, assigneeUserID *int64, expectedRevision int64) (models.ChannelCaptureEntry, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (models.ChannelCaptureEntry, error) {
		return assignInTx(ctx, firmID, entryID, actorUserID, assigneeUserID, expectedRevision)
	})
}

func assignInTx(ctx context.Context, firmID, entryID, actorUserID int64, assigneeUserID *int64, expectedRevision int64) (models.ChannelCaptureEntry, error) {
	if _, err := findEntryForUpdate(ctx, firmID, entryID); err != nil {
		return models.ChannelCaptureEntry{}, err
	}
	if err := checkActiveAssignee(ctx, firmID, assigneeUserID); err != nil {
		return models.ChannelCaptureEntry{}, err
	}

	now := date.Now(ctx)
	assignedBy, assignedAt := assigneeMeta(assigneeUserID, actorUserID, now)
	entry, err := execAssignUpdate(ctx, firmID, entryID, assigneeUserID, assignedBy, assignedAt, now, expectedRevision)
	if err != nil {
		return models.ChannelCaptureEntry{}, err
	}

	return entry, recordInboxActivity(ctx, firmID, actorUserID, "channel_capture.assigned", entry.ID, map[string]any{
		"entry_id": entry.ID, "assigned_user_id": assigneeUserID, "revision": entry.Revision,
	})
}

func execAssignUpdate(ctx context.Context, firmID, entryID int64, assignee, assignedBy *int64, assignedAt *time.Time, now time.Time, rev int64) (models.ChannelCaptureEntry, error) {
	entry, err := db.SelectOne[models.ChannelCaptureEntry](ctx, `UPDATE channel_capture_entries
SET assigned_user_id = ?, assigned_by_user_id = ?, assigned_at = ?, revision = revision + 1, updated_at = ?
WHERE firm_id = ? AND id = ? AND revision = ?
RETURNING *`, assignee, assignedBy, assignedAt, now, firmID, entryID, rev)
	if errors.Is(err, sql.ErrNoRows) {
		return models.ChannelCaptureEntry{}, httperr.Conflict("Esta entrada foi atualizada por outro usuário. Recarregue a página.")
	}

	return entry, err
}

// UpdateStatus transitions an inbox entry between "pending" and "handled" with optimistic revision locking.
func UpdateStatus(ctx context.Context, firmID, entryID, actorUserID int64, status string, expectedRevision int64) (models.ChannelCaptureEntry, error) {
	if status != "pending" && status != "handled" {
		return models.ChannelCaptureEntry{}, httperr.Field("status", "Status inválido.")
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (models.ChannelCaptureEntry, error) {
		return updateStatusInTx(ctx, firmID, entryID, actorUserID, status, expectedRevision)
	})
}

func updateStatusInTx(ctx context.Context, firmID, entryID, actorUserID int64, status string, expectedRevision int64) (models.ChannelCaptureEntry, error) {
	existing, err := findEntryForUpdate(ctx, firmID, entryID)
	if err != nil {
		return models.ChannelCaptureEntry{}, err
	}

	now := date.Now(ctx)
	handledBy, handledAt, needsReply := statusMeta(status, actorUserID, now, existing.NeedsHumanReply)
	entry, err := execStatusUpdate(ctx, firmID, entryID, status, handledBy, handledAt, needsReply, now, expectedRevision)
	if err != nil {
		return models.ChannelCaptureEntry{}, err
	}

	return entry, recordInboxActivity(ctx, firmID, actorUserID, "channel_capture.status_updated", entry.ID, map[string]any{
		"entry_id": entry.ID, "status": entry.Status, "revision": entry.Revision,
	})
}

func execStatusUpdate(ctx context.Context, firmID, entryID int64, status string, handledBy *int64, handledAt *time.Time, needsReply bool, now time.Time, rev int64) (models.ChannelCaptureEntry, error) {
	entry, err := db.SelectOne[models.ChannelCaptureEntry](ctx, `UPDATE channel_capture_entries
SET status = ?, handled_by_user_id = ?, handled_at = ?, needs_human_reply = ?, revision = revision + 1, updated_at = ?
WHERE firm_id = ? AND id = ? AND revision = ?
RETURNING *`, status, handledBy, handledAt, needsReply, now, firmID, entryID, rev)
	if errors.Is(err, sql.ErrNoRows) {
		return models.ChannelCaptureEntry{}, httperr.Conflict("Esta entrada foi atualizada por outro usuário. Recarregue a página.")
	}

	return entry, err
}

func findEntryForUpdate(ctx context.Context, firmID, entryID int64) (models.ChannelCaptureEntry, error) {
	entry, err := model.Query[models.ChannelCaptureEntry]().
		WhereEq("firm_id", firmID).WhereEq("id", entryID).LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.ChannelCaptureEntry{}, httperr.NotFound()
	}

	return entry, err
}

func checkActiveAssignee(ctx context.Context, firmID int64, assigneeUserID *int64) error {
	if assigneeUserID == nil {
		return nil
	}
	_, err := db.SelectOne[int64](ctx, "SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active", firmID, *assigneeUserID)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.Field("assigned_user_id", "Selecione um membro ativo do escritório.")
	}

	return err
}

func assigneeMeta(assigneeUserID *int64, actorUserID int64, now time.Time) (*int64, *time.Time) {
	if assigneeUserID == nil {
		return nil, nil
	}

	return &actorUserID, &now
}

func statusMeta(status string, actorUserID int64, now time.Time, existingNeedsReply bool) (*int64, *time.Time, bool) {
	if status == "handled" {
		return &actorUserID, &now, false
	}

	return nil, nil, existingNeedsReply
}

func recordInboxActivity(ctx context.Context, firmID, actorUserID int64, event string, entryID int64, props map[string]any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: event,
		SubjectType: "channel_capture_entry", SubjectID: &entryID, Metadata: props,
	})

	return err
}
