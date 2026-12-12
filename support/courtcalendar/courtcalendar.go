// Package courtcalendar writes the court calendar. Content is append-only: a
// change adds a revision with the same entry_key, and only the previous row's
// is_current flag flips (ADR 0012). Deadlines are flagged for review, never
// changed.
package courtcalendar

import (
	"context"
	"errors"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/str"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// ErrNotEditable is returned when a revision is not the firm's own.
var ErrNotEditable = errors.New("courtcalendar: global reference data is read-only for firms")

// ErrStale is returned when the revision was replaced by another one meanwhile.
var ErrStale = errors.New("courtcalendar: the entry was changed by someone else")

// Source is the identity an imported suggestion is recorded under.
type Source struct{ System, ExternalID string }

// Revision is the data of one row to insert.
type Revision struct {
	Key       string
	Number    int
	FirmID    *int64
	Fields    models.EntryFields
	Outage    models.OutageFields
	Status    models.EntryStatus
	Reason    *string
	CreatedBy *int64
	Source    *Source
}

// Insert adds one revision row, for firm writes, seeding and imports. Outage
// details are stored only for system_unavailability entries.
func Insert(ctx context.Context, rev Revision) (models.CalendarEntry, error) {
	row := rowFor(rev)
	if err := model.Create(ctx, &row); err != nil {
		return models.CalendarEntry{}, err
	}

	return row, nil
}

func rowFor(rev Revision) models.CalendarEntry {
	f := rev.Fields
	row := models.CalendarEntry{
		EntryKey: rev.Key, Revision: rev.Number, IsCurrent: true, FirmID: rev.FirmID, Scope: f.Scope, Segment: f.Segment,
		CourtID: f.CourtID, CourtUnitID: f.CourtUnitID, AppliesTo: f.AppliesTo, EntryType: f.EntryType,
		StartsOn: f.StartsOn, EndsOn: f.EndsOn, StartsAt: f.StartsAt, EndsAt: f.EndsAt, Title: f.Title,
		LegalBasis: f.LegalBasis, SourceURL: f.SourceURL, Status: rev.Status, ChangeReason: rev.Reason, CreatedByID: rev.CreatedBy,
	}
	extras(&row, rev)

	return row
}

// extras sets the columns most revisions leave empty.
func extras(row *models.CalendarEntry, rev Revision) {
	if rev.Fields.EntryType == deadlines.EntryHoliday && rev.Fields.CivilHoliday {
		yes := true
		row.CivilHoliday = &yes
	}
	if rev.Source != nil {
		row.ImportSource, row.ImportExternalID = &rev.Source.System, &rev.Source.ExternalID
	}
	setOutage(row, rev)
}

func setOutage(row *models.CalendarEntry, rev Revision) {
	if rev.Fields.EntryType != deadlines.EntrySystemUnavailability {
		return
	}
	row.OutageDaytimeMinutes, row.OutageLateNight = rev.Outage.DaytimeMinutes, rev.Outage.LateNight
	row.OutageExtensionGranted = rev.Outage.ExtensionGranted
}

// next flips the current row and inserts the following revision. It fails when
// the row stopped being current (a concurrent change).
func next(ctx context.Context, prev models.CalendarEntry, rev Revision) (models.CalendarEntry, error) {
	rev.Key, rev.Number, rev.FirmID = prev.EntryKey, prev.Revision+1, prev.FirmID
	if prev.ImportSource != nil && prev.ImportExternalID != nil {
		rev.Source = &Source{System: *prev.ImportSource, ExternalID: *prev.ImportExternalID}
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (models.CalendarEntry, error) {
		res, err := db.Exec(ctx, `UPDATE calendar_entries SET is_current = false WHERE id = ? AND is_current`, prev.ID)
		if err != nil {
			return models.CalendarEntry{}, err
		}
		if n, _ := res.RowsAffected(); n == 0 {
			return models.CalendarEntry{}, ErrStale
		}

		return Insert(ctx, rev)
	})
}

func newKey() string { return str.UUID() }

func logEntry(ctx context.Context, e models.CalendarEntry, firmID, actorID int64, action string) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: action, SubjectType: "calendar_entry", SubjectID: &e.ID,
		Metadata: map[string]any{
			"entry_key": e.EntryKey, "revision": e.Revision, "status": e.Status, "entry_type": e.EntryType,
			"starts_on": e.StartsOn, "ends_on": e.EndsOn, "outage_daytime_minutes": e.OutageDaytimeMinutes,
			"outage_late_night": e.OutageLateNight, "outage_extension_granted": e.OutageExtensionGranted,
			"civil_holiday": e.CivilHoliday,
		},
	})

	return err
}

func recalculate(ctx context.Context, prev *models.CalendarEntry, e models.CalendarEntry, actorID int64) error {
	_, err := deadlinecalc.RecalculateForEntryChange(ctx, prev, e, &actorID)

	return err
}
