package publications_test

import (
	"testing"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/publications"
)

func day(y, m, d int) date.Date { return date.Date{Year: y, Month: time.Month(m), Day: d} }

func TestTheRecheckWindowSpansThreeBusinessDays(t *testing.T) {
	t.Parallel()

	cases := []struct{ today, want date.Date }{
		{day(2026, 12, 3), day(2026, 11, 30)},
		// Weekend skipped.
		{day(2026, 12, 7), day(2026, 12, 2)},
		// Mon 02/11 is Finados (Lei 10.607/2002), a national holiday.
		{day(2026, 11, 5), day(2026, 10, 30)},
	}
	for _, c := range cases {
		if got := publications.RecheckStart(c.today, 3); got != c.want {
			t.Errorf("RecheckStart(%s) = %s, want %s", c.today, got, c.want)
		}
	}
}

func TestConsecutiveWeeklyCaseCatchUpsLeaveNoGap(t *testing.T) {
	t.Parallel()

	previous := publications.DailyPlan(day(2026, 11, 30), true)
	current := publications.DailyPlan(day(2026, 12, 7), true)

	if current.CaseFrom == nil || current.CaseFrom.After(previous.To) || *current.CaseFrom != day(2026, 11, 29) {
		t.Fatalf("case catch-up start = %v, want 2026-11-29 reaching the previous Monday", current.CaseFrom)
	}
	if current.From != day(2026, 12, 2) {
		t.Errorf("OAB window start = %s, want 2026-12-02", current.From)
	}
	if publications.DailyPlan(day(2026, 12, 8), false).CaseFrom != nil {
		t.Error("a non catch-up day must plan no case queries")
	}
}
