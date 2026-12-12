package pages

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// EntryRow is one calendar entry revision as the pages show it
// (resources/js/components/calendar/types.ts).
type EntryRow struct {
	ID                     int64                `json:"id"`
	EntryKey               string               `json:"entry_key"`
	Revision               int                  `json:"revision"`
	IsGlobal               bool                 `json:"is_global"`
	Scope                  models.CalendarScope `json:"scope"`
	ScopeLabel             string               `json:"scope_label"`
	Segment                *int                 `json:"segment"`
	CourtID                *int64               `json:"court_id"`
	CourtUnitID            *int64               `json:"court_unit_id"`
	AppliesTo              models.AppliesTo     `json:"applies_to"`
	EntryType              deadlines.EntryType  `json:"entry_type"`
	StartsOn               date.Date            `json:"starts_on"`
	EndsOn                 date.Date            `json:"ends_on"`
	StartsTime             *string              `json:"starts_time"`
	EndsTime               *string              `json:"ends_time"`
	Title                  string               `json:"title"`
	LegalBasis             string               `json:"legal_basis"`
	SourceURL              *string              `json:"source_url"`
	Status                 models.EntryStatus   `json:"status"`
	ChangeReason           *string              `json:"change_reason"`
	ImportSource           *string              `json:"import_source"`
	OutageDaytimeMinutes   *int                 `json:"outage_daytime_minutes"`
	OutageLateNight        *bool                `json:"outage_late_night"`
	OutageExtensionGranted *bool                `json:"outage_extension_granted"`
	CivilHoliday           bool                 `json:"civil_holiday"`
}

// CalendarFilters echoes the calendar's query string.
type CalendarFilters struct {
	CourtID *int64 `json:"court_id"`
	Year    int    `json:"year"`
}

// CalendarIndex is the props of `Erp/Law/Calendar/Index`.
type CalendarIndex struct {
	Firm               models.Firm          `json:"firm"`
	Entries            []EntryRow           `json:"entries"`
	Courts             []models.CourtOption `json:"courts"`
	Filters            CalendarFilters      `json:"filters"`
	PendingSuggestions int                  `json:"pending_suggestions"`
	CanManage          bool                 `json:"can_manage"`
}

// Component is the page file under resources/js/pages.
func (CalendarIndex) Component() string { return "Erp/Law/Calendar/Index" }

// CalendarForm is the props of `Erp/Law/Calendar/Form`, used to create, revise
// and approve a suggestion.
type CalendarForm struct {
	Firm    models.Firm          `json:"firm"`
	Mode    string               `json:"mode"`
	Entry   *EntryRow            `json:"entry"`
	History []EntryRow           `json:"history"`
	Courts  []models.CourtOption `json:"courts"`
}

// Component is the page file under resources/js/pages.
func (CalendarForm) Component() string { return "Erp/Law/Calendar/Form" }

// CalendarSuggestions is the props of `Erp/Law/Calendar/Suggestions`.
type CalendarSuggestions struct {
	Firm        models.Firm `json:"firm"`
	Suggestions []EntryRow  `json:"suggestions"`
	CanManage   bool        `json:"can_manage"`
}

// Component is the page file under resources/js/pages.
func (CalendarSuggestions) Component() string { return "Erp/Law/Calendar/Suggestions" }
