package deadlines_test

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

var statuteRows = [][2]string{
	{"2026-01-01", "Lei 662/1949"},
	{"2026-04-21", "Lei 662/1949"},
	{"2026-05-01", "Lei 662/1949"},
	{"2026-09-07", "Lei 662/1949"},
	{"2026-10-12", "Lei 6.802/1980"},
	{"2026-11-02", "Lei 662/1949"},
	{"2026-11-15", "Lei 662/1949"},
	{"2026-11-20", "Lei 14.759/2023"},
	{"2026-12-25", "Lei 662/1949"},
}

func TestNationalCalendarCitesTheStatutes(t *testing.T) {
	t.Parallel()
	var any courtref.Ref
	cal := deadlines.National{}
	for _, row := range statuteRows {
		reason, ok := cal.Reason(any, dt(row[0]))
		if !ok || reason.Kind != deadlines.Holiday || !strings.Contains(reason.LegalBasis, row[1]) {
			t.Errorf("%s: %+v %v, want holiday citing %s", row[0], reason, ok, row[1])
		}
	}
}

func TestNationalCalendarLeavesMovableDaysToLocalCalendars(t *testing.T) {
	t.Parallel()
	var any courtref.Ref
	cal := deadlines.National{}
	// Lei 14.759/2023 was published on 22/12/2023: Mon 20/11/2023 was an ordinary business day.
	for _, day := range []string{"2023-11-20", "2026-04-03", "2026-06-04", "2026-08-11"} {
		// Good Friday, Corpus Christi (local calendars, #25) and 11/08 (Justiça Federal only).
		if reason, ok := cal.Reason(any, dt(day)); ok {
			t.Errorf("%s should be a business day, got %+v", day, reason)
		}
	}
	federal := court("4.03")
	for day, basis := range map[string]string{"2026-08-11": "Art. 62, IV", "2026-12-08": "Lei 6.741/1979"} {
		reason, ok := cal.Reason(federal, dt(day))
		assertTrue(t, day+" federal", ok && strings.Contains(reason.LegalBasis, basis))
	}
	if reason, _ := cal.Reason(any, dt("2026-03-07")); reason.Kind != deadlines.Weekend {
		t.Errorf("Saturday kind = %s", reason.Kind)
	}
}

func TestEasterAndDerivedMovableDates(t *testing.T) {
	t.Parallel()
	// Known Gregorian Easter Sundays.
	for year, want := range map[int]string{2024: "2024-03-31", 2025: "2025-04-20", 2026: "2026-04-05", 2027: "2027-03-28", 2028: "2028-04-16"} {
		if got := deadlines.EasterSunday(year); got != dt(want) {
			t.Errorf("Easter %d = %s, want %s", year, got, want)
		}
	}
	federal := court("4.03")
	// Carnaval 2027: Easter 28/03 − 48 = Mon 08/02, − 47 = Tue 09/02.
	for _, day := range []string{"2027-02-08", "2027-02-09"} {
		reason, ok := deadlines.National{}.Reason(federal, dt(day))
		assertTrue(t, day+" is Art. 62, III", ok && strings.Contains(reason.LegalBasis, "Art. 62, III"))
	}
	// Ash Wednesday is not listed in Art. 62.
	if _, ok := (deadlines.National{}).Reason(federal, dt("2027-02-10")); ok {
		t.Error("Ash Wednesday should be a business day")
	}
}

func assertRecessBounds(t *testing.T) {
	t.Helper()
	for day, want := range map[string]bool{"2026-12-20": true, "2027-01-20": true, "2026-12-19": false, "2027-01-21": false} {
		if got := deadlines.InRecess(dt(day)); got != want {
			t.Errorf("InRecess(%s) = %v", day, got)
		}
	}
}

func TestRecessAndCourtReferenceParsing(t *testing.T) {
	t.Parallel()
	assertRecessBounds(t)
	tjsp := court("8.26")
	if code, _ := tjsp.Code(); code != "8.26" || tjsp.IsFederalJustice() {
		t.Errorf("tjsp %v", tjsp)
	}
	assertTrue(t, "cnj number is federal", court("0001234-56.2026.4.03.6100").IsFederalJustice())
	// court_ref format agreed with #8/#25: "J.TR" with an optional "/unit_id".
	unit := court("8.26/0100")
	if code, _ := unit.Code(); code != "8.26/0100" || unit.Unit != "0100" {
		t.Errorf("unit %v", unit)
	}
	for _, bad := range []string{"8.26/", "", "TJSP", "0.26", "8.2"} {
		if _, ok := courtref.Parse(bad); ok {
			t.Errorf("%q should not parse", bad)
		}
	}
}
