package tjspcalendar

import (
	"context"
	"fmt"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/str"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtcalendar"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

func insertSuggestion(ctx context.Context, kind FeedKind, item row, text string, scope models.CalendarScope, startsOn, endsOn date.Date, extID string, muni municipality, tjsp *models.Court, comarca models.CourtUnit, report *ImportReport) error {
	courtID, courtUnitID := scopeTargets(scope, tjsp.ID, comarca.ID)
	covered, err := coveredByActiveGlobal(ctx, scope, courtID, courtUnitID, startsOn, endsOn)
	if err != nil || covered {
		if err == nil {
			report.Duplicates++
		}
		return err
	}
	rev := buildRevision(kind, item, text, scope, courtID, courtUnitID, startsOn, endsOn, extID, muni)
	if _, err := courtcalendar.Insert(ctx, rev); err != nil {
		return err
	}
	report.Created++

	return nil
}

func scopeTargets(scope models.CalendarScope, courtID, comarcaID int64) (*int64, *int64) {
	var cid, uid *int64
	if scope != models.ScopeNational {
		cid = &courtID
	}
	if scope == models.ScopeUnit {
		uid = &comarcaID
	}

	return cid, uid
}

func buildRevision(kind FeedKind, item row, text string, scope models.CalendarScope, courtID, courtUnitID *int64, startsOn, endsOn date.Date, extID string, muni municipality) courtcalendar.Revision {
	desc := truncateRunes(strings.TrimSpace(item.Description), 400)
	src := pickSourceURL(item.DJE)
	reason := fmt.Sprintf("Importado do TJSP para %s (%d)", muni.Name, muni.Code)

	return courtcalendar.Revision{
		Key: str.UUID(), Number: 1, Status: models.EntrySuggested, Reason: &reason,
		Source: &courtcalendar.Source{System: ImportSource, ExternalID: extID},
		Fields: models.EntryFields{
			Scope: scope, CourtID: courtID, CourtUnitID: courtUnitID, AppliesTo: classifyRecords(text),
			EntryType: classifyType(kind, text), StartsOn: startsOn, EndsOn: endsOn,
			Title: desc, LegalBasis: "Conforme TJSP (Expediente Forense): " + desc, SourceURL: &src,
		},
	}
}

func pickSourceURL(dje *string) string {
	if dje != nil && strings.HasPrefix(*dje, "http") && !strings.Contains(*dje, "Mensagem.pdf") {
		return truncateRunes(*dje, 1000)
	}

	return truncateRunes(feedPage, 1000)
}

func coveredByActiveGlobal(ctx context.Context, scope models.CalendarScope, courtID, courtUnitID *int64, startsOn, endsOn date.Date) (bool, error) {
	candidates, err := model.Query[models.CalendarEntry]().
		WhereNull("firm_id").WhereEq("is_current", true).WhereEq("status", models.EntryActive).
		WhereEq("scope", scope).WhereEq("starts_on", startsOn).WhereEq("ends_on", endsOn).Get(ctx)
	if err != nil {
		return false, err
	}
	for _, e := range candidates {
		if equalOptInt64(e.CourtID, courtID) && equalOptInt64(e.CourtUnitID, courtUnitID) {
			return true, nil
		}
	}

	return false, nil
}

func equalOptInt64(a, b *int64) bool {
	if a == nil || b == nil {
		return a == nil && b == nil
	}

	return *a == *b
}

// ParseDateRange parses "dd/MM/yyyy" or "dd/MM/yyyy a dd/MM/yyyy" (inclusive).
func ParseDateRange(text string) (date.Date, date.Date, bool) {
	fromStr, toStr, hasRange := strings.Cut(text, " a ")
	from, ok := parseDMY(fromStr)
	if !ok {
		return date.Date{}, date.Date{}, false
	}
	if !hasRange {
		return from, from, true
	}
	to, ok := parseDMY(toStr)
	if !ok || from.After(to) {
		return date.Date{}, date.Date{}, false
	}

	return from, to, true
}

func parseDMY(s string) (date.Date, bool) {
	parts := strings.Split(strings.TrimSpace(s), "/")
	if len(parts) != 3 {
		return date.Date{}, false
	}
	day, errD := strconv.Atoi(parts[0])
	month, errM := strconv.Atoi(parts[1])
	year, errY := strconv.Atoi(parts[2])
	if errD != nil || errM != nil || errY != nil || day < 1 || month < 1 || month > 12 {
		return date.Date{}, false
	}
	t := time.Date(year, time.Month(month), day, 0, 0, 0, 0, time.UTC)
	if t.Year() != year || int(t.Month()) != month || t.Day() != day {
		return date.Date{}, false
	}

	return date.Date{Year: year, Month: time.Month(month), Day: day}, true
}

// IsArticle220Window reports whether a suspension falls inside 07–20/01 (already
// handled by the engine per Art. 220 CPC / Res. CNJ 244/2016) without closing
// the court.
func IsArticle220Window(startsOn, endsOn date.Date, normalized string) bool {
	inWindow := func(d date.Date) bool { return d.Month == time.January && d.Day >= 7 && d.Day <= 20 }

	return inWindow(startsOn) && inWindow(endsOn) && startsOn.Year == endsOn.Year && !strings.Contains(normalized, "EXPEDIENTE")
}

func classifyScope(normalized string) models.CalendarScope {
	if strings.Contains(normalized, "CNJ") && strings.Contains(normalized, "TERRITORIO NACIONAL") {
		return models.ScopeNational
	}
	if strings.Contains(normalized, "PROVIMENTO CSM") {
		return models.ScopeTribunal
	}

	return models.ScopeUnit
}

func classifyType(kind FeedKind, normalized string) deadlines.EntryType {
	if strings.Contains(normalized, "RECESSO") {
		return deadlines.EntryRecess
	}
	if kind == FeedHolidays {
		return classifyHolidayType(normalized)
	}
	if strings.Contains(normalized, "EXPEDIENTE") {
		return deadlines.EntryNoCourtBusiness
	}

	return deadlines.EntryDeadlineSuspension
}

func classifyHolidayType(normalized string) deadlines.EntryType {
	if strings.Contains(normalized, "SUSPENSAO") {
		return deadlines.EntryNoCourtBusiness
	}

	return deadlines.EntryHoliday
}

func classifyRecords(normalized string) models.AppliesTo {
	if strings.Contains(normalized, "PROCESSOS FISICOS") || strings.Contains(normalized, "AUTOS FISICOS") {
		return models.AppliesPhysical
	}
	if strings.Contains(normalized, "PROCESSOS ELETRONICOS") || strings.Contains(normalized, "AUTOS ELETRONICOS") {
		return models.AppliesElectronic
	}

	return models.AppliesAll
}

func externalID(kind FeedKind, scope models.CalendarScope, municipalityCode int64, rawDate, normalized string) string {
	place := "estado"
	if scope == models.ScopeUnit {
		place = strconv.FormatInt(municipalityCode, 10)
	}

	return fmt.Sprintf("%s|%s|%s|%s", kind.key(), place, strings.TrimSpace(rawDate), normalized)
}

// Normalize uppercases text, removes Portuguese accents, maps dashes to '-',
// and collapses whitespace for deduplication and classification.
func Normalize(text string) string {
	var b strings.Builder
	for _, r := range text {
		b.WriteRune(foldRune(r))
	}

	return strings.Join(strings.Fields(strings.ToUpper(b.String())), " ")
}

func foldRune(r rune) rune {
	switch r {
	case 'á', 'à', 'â', 'ã', 'Á', 'À', 'Â', 'Ã':
		return 'A'
	case 'é', 'ê', 'É', 'Ê':
		return 'E'
	case 'í', 'Í':
		return 'I'
	case 'ó', 'ô', 'õ', 'Ó', 'Ô', 'Õ':
		return 'O'
	case 'ú', 'ü', 'Ú', 'Ü':
		return 'U'
	case 'ç', 'Ç':
		return 'C'
	case '–', '—':
		return '-'
	}

	return r
}

func truncateRunes(text string, max int) string {
	runes := []rune(text)
	if len(runes) <= max {
		return text
	}

	return string(runes[:max])
}
