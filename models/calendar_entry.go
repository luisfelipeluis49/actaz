package models

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// The calendar permissions.
const (
	PermissionCalendarView   = "law.calendar.view"
	PermissionCalendarManage = "law.calendar.manage"
)

// CalendarScope is which deadlines an entry can affect.
type CalendarScope string

// The scopes: every court, one CNJ segment, one tribunal, one unit and its descendants.
const (
	ScopeNational CalendarScope = "national"
	ScopeSegment  CalendarScope = "segment"
	ScopeTribunal CalendarScope = "tribunal"
	ScopeUnit     CalendarScope = "unit"
)

// AppliesTo is which records an entry covers. Only "all" is applied while cases
// do not record their medium.
type AppliesTo string

// The records an entry may cover.
const (
	AppliesAll        AppliesTo = "all"
	AppliesElectronic AppliesTo = "electronic"
	AppliesPhysical   AppliesTo = "physical"
)

// EntryStatus is where a revision stands.
type EntryStatus string

// The statuses. A suggestion is never applied until a user approves it for
// their firm.
const (
	EntrySuggested EntryStatus = "suggested"
	EntryActive    EntryStatus = "active"
	EntryRevoked   EntryStatus = "revoked"
	EntryRejected  EntryStatus = "rejected"
)

// CalendarEntry is one revision of a calendar entry. Content is append-only: a
// change adds a revision with the same entry_key, and only the previous row's
// is_current flag flips (ADR 0012). A nil FirmID is global reference data.
type CalendarEntry struct {
	ID                     int64               `json:"id"`
	EntryKey               string              `json:"entry_key"`
	Revision               int                 `json:"revision"`
	IsCurrent              bool                `json:"is_current" db:",default"`
	FirmID                 *int64              `json:"firm_id"`
	Scope                  CalendarScope       `json:"scope"`
	Segment                *int                `json:"segment"`
	CourtID                *int64              `json:"court_id"`
	CourtUnitID            *int64              `json:"court_unit_id"`
	AppliesTo              AppliesTo           `json:"applies_to"`
	EntryType              deadlines.EntryType `json:"entry_type"`
	StartsOn               date.Date           `json:"starts_on"`
	EndsOn                 date.Date           `json:"ends_on"`
	StartsAt               *time.Time          `json:"starts_at"`
	EndsAt                 *time.Time          `json:"ends_at"`
	Title                  string              `json:"title"`
	LegalBasis             string              `json:"legal_basis"`
	SourceURL              *string             `json:"source_url"`
	Status                 EntryStatus         `json:"status"`
	ChangeReason           *string             `json:"change_reason"`
	CreatedByID            *int64              `json:"created_by_id"`
	ImportSource           *string             `json:"import_source"`
	ImportExternalID       *string             `json:"import_external_id"`
	OutageDaytimeMinutes   *int                `json:"outage_daytime_minutes"`
	OutageLateNight        *bool               `json:"outage_late_night"`
	OutageExtensionGranted *bool               `json:"outage_extension_granted"`
	CivilHoliday           *bool               `json:"civil_holiday"`
	CreatedAt              time.Time           `json:"created_at"`
	UpdatedAt              time.Time           `json:"updated_at"`
}

// TableName is the plural table's real name.
func (CalendarEntry) TableName() string { return "calendar_entries" }

// EntryFields is the editable content of an entry, shared by creation,
// revision, approval and seeding.
type EntryFields struct {
	Scope        CalendarScope
	Segment      *int
	CourtID      *int64
	CourtUnitID  *int64
	AppliesTo    AppliesTo
	EntryType    deadlines.EntryType
	StartsOn     date.Date
	EndsOn       date.Date
	StartsAt     *time.Time
	EndsAt       *time.Time
	Title        string
	LegalBasis   string
	SourceURL    *string
	CivilHoliday bool
}

// OutageFields are the outage details of a system_unavailability revision. All
// nil means not recorded.
type OutageFields struct {
	DaytimeMinutes   *int
	LateNight        *bool
	ExtensionGranted *bool
}

// IsRecorded reports whether any detail was given.
func (o OutageFields) IsRecorded() bool {
	return o.DaytimeMinutes != nil || o.LateNight != nil || o.ExtensionGranted != nil
}

// IsGlobal is true for reference data no firm owns.
func (e CalendarEntry) IsGlobal() bool { return e.FirmID == nil }

// IsCivilHoliday is a holiday entry that is also a civil holiday (state or
// municipal law).
func (e CalendarEntry) IsCivilHoliday() bool {
	return e.EntryType == deadlines.EntryHoliday && e.CivilHoliday != nil && *e.CivilHoliday
}

// Fields is the editable content of the revision.
func (e CalendarEntry) Fields() EntryFields {
	return EntryFields{
		Scope: e.Scope, Segment: e.Segment, CourtID: e.CourtID, CourtUnitID: e.CourtUnitID, AppliesTo: e.AppliesTo,
		EntryType: e.EntryType, StartsOn: e.StartsOn, EndsOn: e.EndsOn, StartsAt: e.StartsAt, EndsAt: e.EndsAt,
		Title: e.Title, LegalBasis: e.LegalBasis, SourceURL: e.SourceURL, CivilHoliday: e.IsCivilHoliday(),
	}
}

// Outage is the outage details of the revision.
func (e CalendarEntry) Outage() OutageFields {
	return OutageFields{DaytimeMinutes: e.OutageDaytimeMinutes, LateNight: e.OutageLateNight, ExtensionGranted: e.OutageExtensionGranted}
}

// OutageDetails is the engine's view of the outage: nil for other entry types
// and for outage entries recorded before the details existed, which the engine
// treats as "a court act grants the extension".
func (e CalendarEntry) OutageDetails() *deadlines.Outage {
	fields := e.Outage()
	if e.EntryType != deadlines.EntrySystemUnavailability || !fields.IsRecorded() {
		return nil
	}
	out := deadlines.Outage{}
	if fields.DaytimeMinutes != nil && *fields.DaytimeMinutes > 0 {
		out.DaytimeMinutes = *fields.DaytimeMinutes
	}
	out.LateNight = fields.LateNight != nil && *fields.LateNight
	out.ExtensionGranted = fields.ExtensionGranted != nil && *fields.ExtensionGranted

	return &out
}

// Ref names the revision in a stored calculation.
func (e CalendarEntry) Ref() deadlines.EntryRef {
	return deadlines.EntryRef{EntryKey: e.EntryKey, Revision: e.Revision}
}

// ImportIdentity is the (source, external id) pair a firm's decision on a
// global suggestion is recorded under.
func (e CalendarEntry) ImportIdentity() (string, string) {
	source, external := "suggestion", e.EntryKey
	if e.ImportSource != nil {
		source = *e.ImportSource
	}
	if e.ImportExternalID != nil {
		external = *e.ImportExternalID
	}

	return source, external
}

// FindCalendarEntry is the current revision with this id that the firm may see
// (global or its own), or sql.ErrNoRows.
func FindCalendarEntry(ctx context.Context, firmID, id int64) (CalendarEntry, error) {
	return model.Query[CalendarEntry]().WhereEq("id", id).WhereEq("is_current", true).
		WhereRaw("(firm_id IS NULL OR firm_id = ?)", firmID).First(ctx)
}

// History is every revision of the entry, newest first.
func (e CalendarEntry) History(ctx context.Context) ([]CalendarEntry, error) {
	return model.Query[CalendarEntry]().WhereEq("entry_key", e.EntryKey).OrderByDesc("revision").Get(ctx)
}

// PendingSuggestions are the suggestions the firm still has to decide on:
// global or its own, minus those it already approved or rejected.
func PendingSuggestions(ctx context.Context, firmID int64) ([]CalendarEntry, error) {
	suggestions, err := model.Query[CalendarEntry]().WhereEq("is_current", true).WhereEq("status", string(EntrySuggested)).
		WhereRaw("(firm_id IS NULL OR firm_id = ?)", firmID).OrderBy("starts_on").OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	decided, err := decidedIdentities(ctx, firmID)
	if err != nil {
		return nil, err
	}
	pending := suggestions[:0]
	for _, s := range suggestions {
		source, external := s.ImportIdentity()
		if s.FirmID != nil || !decided[[2]string{source, external}] {
			pending = append(pending, s)
		}
	}

	return pending, nil
}

func decidedIdentities(ctx context.Context, firmID int64) (map[[2]string]bool, error) {
	rows, err := model.Query[CalendarEntry]().WhereEq("firm_id", firmID).WhereRaw("import_source IS NOT NULL").Get(ctx)
	if err != nil {
		return nil, err
	}
	decided := make(map[[2]string]bool, len(rows))
	for _, row := range rows {
		if row.ImportSource != nil && row.ImportExternalID != nil {
			decided[[2]string{*row.ImportSource, *row.ImportExternalID}] = true
		}
	}

	return decided, nil
}

// IsNotFound reports a missing row.
func IsNotFound(err error) bool { return errors.Is(err, sql.ErrNoRows) }
