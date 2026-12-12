package calendar

import (
	"strconv"
	"time"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// indexPath is the calendar page.
const indexPath = "/erp/juridico/calendario"

// suggestionsPath is the suggestions inbox.
const suggestionsPath = indexPath + "/sugestoes"

func entryRow(e models.CalendarEntry, courts []models.CourtOption) pages.EntryRow {
	return pages.EntryRow{
		ID: e.ID, EntryKey: e.EntryKey, Revision: e.Revision, IsGlobal: e.IsGlobal(), Scope: e.Scope,
		ScopeLabel: scopeLabel(e, courts), Segment: e.Segment, CourtID: e.CourtID, CourtUnitID: e.CourtUnitID,
		AppliesTo: e.AppliesTo, EntryType: e.EntryType, StartsOn: e.StartsOn, EndsOn: e.EndsOn,
		StartsTime: localTime(e.StartsAt), EndsTime: localTime(e.EndsAt), Title: e.Title, LegalBasis: e.LegalBasis,
		SourceURL: e.SourceURL, Status: e.Status, ChangeReason: e.ChangeReason, ImportSource: e.ImportSource,
		OutageDaytimeMinutes: e.OutageDaytimeMinutes, OutageLateNight: e.OutageLateNight,
		OutageExtensionGranted: e.OutageExtensionGranted, CivilHoliday: e.IsCivilHoliday(),
	}
}

func entryRows(entries []models.CalendarEntry, courts []models.CourtOption) []pages.EntryRow {
	rows := make([]pages.EntryRow, 0, len(entries))
	for _, e := range entries {
		rows = append(rows, entryRow(e, courts))
	}

	return rows
}

func scopeLabel(e models.CalendarEntry, courts []models.CourtOption) string {
	switch e.Scope {
	case models.ScopeNational:
		return "Nacional"
	case models.ScopeSegment:
		return "Segmento J = " + strconv.Itoa(deref(e.Segment))
	case models.ScopeTribunal:
		return labelOr(courts, "Tribunal", func(c models.CourtOption) bool {
			return e.CourtID != nil && c.CourtID == *e.CourtID && c.CourtUnitID == nil
		})
	}

	return labelOr(courts, "Unidade", func(c models.CourtOption) bool {
		return c.CourtUnitID != nil && e.CourtUnitID != nil && *c.CourtUnitID == *e.CourtUnitID
	})
}

func labelOr(courts []models.CourtOption, fallback string, match func(models.CourtOption) bool) string {
	for _, c := range courts {
		if match(c) {
			return c.Label
		}
	}

	return fallback
}

// localTime is the São Paulo wall-clock time of a stored instant, as HH:MM.
func localTime(at *time.Time) *string {
	if at == nil {
		return nil
	}
	text := at.In(zone.Location).Format("15:04")

	return &text
}
