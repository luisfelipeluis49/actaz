package models

import (
	"context"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// LoadCourtCalendar is the per-court calendar of a firm's deadline, so the
// engine itself stays pure. It applies the active, current entries that are
// global or the firm's own, whose scope matches the court and that end on or
// after from. Entries limited to electronic or physical records are reported
// but not applied.
func LoadCourtCalendar(ctx context.Context, firmID int64, ref courtref.Ref, from date.Date) (*deadlines.CourtCalendar, error) {
	court, err := CourtFor(ctx, ref)
	if err != nil {
		return nil, err
	}
	rows, err := activeEntries(ctx, firmID, court, ref, from)
	if err != nil {
		return nil, err
	}
	years, err := coveredYears(ctx, court)
	if err != nil {
		return nil, err
	}
	applied, specific := partitionEntries(rows)

	return deadlines.NewCourtCalendar(applied, years).WithRecordsSpecific(specific), nil
}

func activeEntries(ctx context.Context, firmID int64, court *Court, ref courtref.Ref, from date.Date) ([]CalendarEntry, error) {
	scope, args, err := scopeFilter(ctx, court, ref)
	if err != nil {
		return nil, err
	}

	return model.Query[CalendarEntry]().WhereEq("is_current", true).WhereEq("status", string(EntryActive)).
		WhereRaw("(firm_id IS NULL OR firm_id = ?)", firmID).WhereRaw("ends_on >= ?", from).WhereRaw(scope, args...).
		OrderBy("starts_on").OrderBy("id").Get(ctx)
}

// scopeFilter is the OR of the scopes that can match the court.
func scopeFilter(ctx context.Context, court *Court, ref courtref.Ref) (string, []any, error) {
	clauses, args := []string{"scope = 'national'"}, []any{}
	if ref.Segment != 0 {
		clauses = append(clauses, "(scope = 'segment' AND segment = ?)")
		args = append(args, int(ref.Segment))
	}
	if court != nil {
		more, extra, err := courtClauses(ctx, court, ref)
		if err != nil {
			return "", nil, err
		}
		clauses, args = append(clauses, more...), append(args, extra...)
	}

	return "(" + strings.Join(clauses, " OR ") + ")", args, nil
}

// courtClauses are the tribunal and unit scopes of a known court.
func courtClauses(ctx context.Context, court *Court, ref courtref.Ref) ([]string, []any, error) {
	clauses, args := []string{"(scope = 'tribunal' AND court_id = ?)"}, []any{court.ID}
	chain, err := UnitChain(ctx, court, ref)
	if err != nil || len(chain) == 0 {
		return clauses, args, err
	}

	return append(clauses, unitClause(len(chain))), append(args, unitIDs(chain)...), nil
}

func unitClause(n int) string {
	marks := strings.TrimSuffix(strings.Repeat("?,", n), ",")

	return "(scope = 'unit' AND court_unit_id IN (" + marks + "))"
}

func unitIDs(chain []CourtUnit) []any {
	ids := make([]any, 0, len(chain))
	for _, unit := range chain {
		ids = append(ids, unit.ID)
	}

	return ids
}

func coveredYears(ctx context.Context, court *Court) ([]int, error) {
	if court == nil {
		return nil, nil
	}
	rows, err := model.Query[CourtCalendarYear]().WhereEq("court_id", court.ID).Get(ctx)
	if err != nil {
		return nil, err
	}
	years := make([]int, 0, len(rows))
	for _, row := range rows {
		years = append(years, row.Year)
	}

	return years, nil
}

func partitionEntries(rows []CalendarEntry) (applied, specific []deadlines.LocalEntry) {
	for _, row := range rows {
		if row.AppliesTo == AppliesAll {
			applied = append(applied, row.LocalEntry())
		} else {
			specific = append(specific, row.LocalEntry())
		}
	}

	return applied, specific
}

// LocalEntry is the engine's view of the revision.
func (e CalendarEntry) LocalEntry() deadlines.LocalEntry {
	return deadlines.LocalEntry{
		Ref: e.Ref(), Type: e.EntryType, StartsOn: e.StartsOn, EndsOn: e.EndsOn, Title: e.Title,
		LegalBasis: e.LegalBasis, Outage: e.OutageDetails(), CivilHoliday: e.IsCivilHoliday(),
	}
}
