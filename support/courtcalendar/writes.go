package courtcalendar

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// reasonApproved and reasonRejected are the default notes of a decision on a
// suggestion.
const (
	reasonApproved = "Sugestão aprovada"
	reasonRejected = "Sugestão rejeitada"
)

// CreateForFirm creates a firm-owned entry that takes effect immediately, then
// flags the deadlines it affects. Outage is ignored for other entry types.
func CreateForFirm(ctx context.Context, firmID, actorID int64, fields models.EntryFields, outage models.OutageFields) (models.CalendarEntry, error) {
	var entry models.CalendarEntry
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var err error
		entry, err = Insert(ctx, Revision{
			Key: newKey(), Number: 1, FirmID: &firmID, Fields: fields, Outage: outage, Status: models.EntryActive, CreatedBy: &actorID,
		})
		if err != nil {
			return err
		}
		if err := logEntry(ctx, entry, firmID, actorID, "calendar_entry.created"); err != nil {
			return err
		}

		return recalculate(ctx, nil, entry, actorID)
	})

	return entry, err
}

// Revise adds a revision with new content. The old revision stays stored.
func Revise(ctx context.Context, prev models.CalendarEntry, actorID int64, fields models.EntryFields, outage models.OutageFields, reason string) (models.CalendarEntry, error) {
	return change(ctx, prev, actorID, "calendar_entry.revised", Revision{
		Fields: fields, Outage: outage, Status: prev.Status, Reason: &reason,
	})
}

// Revoke revokes the entry with a new revision. Revocation is the
// safety-relevant direction (spike 0008 §6).
func Revoke(ctx context.Context, prev models.CalendarEntry, actorID int64, reason string) (models.CalendarEntry, error) {
	return change(ctx, prev, actorID, "calendar_entry.revoked", Revision{
		Fields: prev.Fields(), Outage: prev.Outage(), Status: models.EntryRevoked, Reason: &reason,
	})
}

// change writes a firm entry's next revision, logs it and flags affected deadlines.
func change(ctx context.Context, prev models.CalendarEntry, actorID int64, action string, rev Revision) (models.CalendarEntry, error) {
	if prev.FirmID == nil {
		return models.CalendarEntry{}, ErrNotEditable
	}
	rev.CreatedBy = &actorID
	var entry models.CalendarEntry
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var err error
		if entry, err = next(ctx, prev, rev); err != nil {
			return err
		}
		if err := logEntry(ctx, entry, *prev.FirmID, actorID, action); err != nil {
			return err
		}

		return recalculate(ctx, &prev, entry, actorID)
	})

	return entry, err
}

// Approve approves a suggestion for one firm (owner decision, ADR 0012): a firm
// suggestion becomes active in a new revision; a global suggestion is copied
// into an active entry owned by the firm and stays global.
func Approve(ctx context.Context, prev models.CalendarEntry, firmID, actorID int64, fields models.EntryFields, outage models.OutageFields) (models.CalendarEntry, error) {
	reason := reasonApproved
	var entry models.CalendarEntry
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var err error
		entry, err = decide(ctx, prev, firmID, actorID, Revision{Fields: fields, Outage: outage, Status: models.EntryActive, Reason: &reason})
		if err != nil {
			return err
		}
		if err := logEntry(ctx, entry, firmID, actorID, "calendar_entry.suggestion_approved"); err != nil {
			return err
		}

		return recalculate(ctx, nil, entry, actorID)
	})

	return entry, err
}

// Reject records that the firm will not use a suggestion, so the inbox stops
// showing it. Nothing is applied.
func Reject(ctx context.Context, prev models.CalendarEntry, firmID, actorID int64, reason *string) (models.CalendarEntry, error) {
	note := reasonRejected
	if reason != nil {
		note = *reason
	}
	var entry models.CalendarEntry
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var err error
		entry, err = decide(ctx, prev, firmID, actorID, Revision{Fields: prev.Fields(), Outage: prev.Outage(), Status: models.EntryRejected, Reason: &note})
		if err != nil {
			return err
		}

		return logEntry(ctx, entry, firmID, actorID, "calendar_entry.suggestion_rejected")
	})

	return entry, err
}

// decide writes a firm's decision on a suggestion: a new revision of its own
// entry, or a first revision of a copy of a global one.
func decide(ctx context.Context, prev models.CalendarEntry, firmID, actorID int64, rev Revision) (models.CalendarEntry, error) {
	rev.CreatedBy = &actorID
	if prev.FirmID != nil && *prev.FirmID == firmID {
		return next(ctx, prev, rev)
	}
	system, external := prev.ImportIdentity()
	rev.Key, rev.Number, rev.FirmID, rev.Source = newKey(), 1, &firmID, &Source{System: system, ExternalID: external}

	return Insert(ctx, rev)
}
