package deadlines_test

import (
	"fmt"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

func proceduralAt(kind deadlines.TriggerKind, trigger string, length int, code string) deadlines.Request {
	return onCourt(procedural(kind, trigger, length), code)
}

func substantiveDays(trigger string, days int, code string) deadlines.Request {
	return onCourt(substantive(trigger, days, deadlines.Days), code)
}

func natureOf(req deadlines.Request, nature deadlines.Nature) deadlines.Request {
	req.SubstantiveNature = nature

	return req
}

// entry is a single-revision court calendar entry (Provimento CSM nº 2.813/2025).
func entry(key string, kind deadlines.EntryType, from, to, title string) deadlines.LocalEntry {
	return deadlines.LocalEntry{
		Ref:        deadlines.EntryRef{EntryKey: key, Revision: 1},
		Type:       kind,
		StartsOn:   dt(from),
		EndsOn:     dt(to),
		Title:      title,
		LegalBasis: "Provimento CSM nº 2.813/2025",
	}
}

func civilEntry(key, on, title string) deadlines.LocalEntry {
	e := entry(key, deadlines.EntryHoliday, on, on, title)
	e.CivilHoliday = true

	return e
}

func outageEntry(day string, details *deadlines.Outage) deadlines.LocalEntry {
	e := entry(fmt.Sprintf("outage-%s", day), deadlines.EntrySystemUnavailability, day, day, "eproc indisponível")
	e.Outage = details

	return e
}

func minutes(n int) *deadlines.Outage { return &deadlines.Outage{DaytimeMinutes: n} }

func lateNight() *deadlines.Outage { return &deadlines.Outage{LateNight: true} }

func granted() *deadlines.Outage { return &deadlines.Outage{ExtensionGranted: true} }

func calendarOf(entries ...deadlines.LocalEntry) *deadlines.CourtCalendar {
	return deadlines.NewCourtCalendar(entries, []int{2026})
}

func calcOn(t *testing.T, cal *deadlines.CourtCalendar, req deadlines.Request) deadlines.Calculation {
	t.Helper()
	got, err := cal.Calculate(req)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	return got
}
