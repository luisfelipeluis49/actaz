package feature_test

import (
	"slices"
	"strings"
	"testing"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/obligations"
	"github.com/luisfelipeluis49/actaz/support/exportguard"
)

func wantDatePtr(t *testing.T, got *date.Date, want string) {
	t.Helper()
	if got == nil || *got != obDate(t, want) {
		t.Fatalf("got %v, want %s", got, want)
	}
}

func wantSlotPtr(t *testing.T, got *int64, want int64, msg string) {
	t.Helper()
	if got == nil || *got != want {
		t.Fatalf("%s: got %v, want %d", msg, got, want)
	}
}

func TestMonthlyRecurrenceClampsToMonthEndAndNeverDrifts(t *testing.T) {
	t.Parallel()

	if got := obligations.AddMonthsClamped(obDate(t, "2028-01-31"), 1); got != obDate(t, "2028-02-29") {
		t.Fatalf("got %s, want 2028-02-29", got)
	}
	if got := obligations.AddMonthsClamped(obDate(t, "2028-01-31"), 2); got != obDate(t, "2028-03-31") {
		t.Fatalf("got %s, want 2028-03-31", got)
	}
	if got := obligations.AddMonthsClamped(obDate(t, "2027-01-31"), 1); got != obDate(t, "2027-02-28") {
		t.Fatalf("got %s, want 2027-02-28", got)
	}
	if got := obligations.AddMonthsClamped(obDate(t, "2027-11-30"), 3); got != obDate(t, "2028-02-29") {
		t.Fatalf("got %s, want 2028-02-29", got)
	}
	start := obDate(t, "2028-01-31")
	wantDatePtr(t, obligations.OccurrenceDueOn(start, models.RecurrenceMonthly, nil, 1, nil), "2028-02-29")
	wantDatePtr(t, obligations.OccurrenceDueOn(start, models.RecurrenceMonthly, nil, 2, nil), "2028-03-31")
	wantDatePtr(t, obligations.OccurrenceDueOn(start, models.RecurrenceMonthly, nil, 3, nil), "2028-04-30")
}

func TestYearlyRecurrenceHandles29February(t *testing.T) {
	t.Parallel()

	start := obDate(t, "2028-02-29")
	wantDatePtr(t, obligations.OccurrenceDueOn(start, models.RecurrenceYearly, nil, 1, nil), "2029-02-28")
	wantDatePtr(t, obligations.OccurrenceDueOn(start, models.RecurrenceYearly, nil, 4, nil), "2032-02-29")
	if got := obligations.AddMonthsClamped(start, 12); got != obDate(t, "2029-02-28") {
		t.Fatalf("got %s, want 2029-02-28", got)
	}
}

func TestRecurrenceStopsAfterItsEndAndCustomDaysCountCivilDays(t *testing.T) {
	t.Parallel()

	start := obDate(t, "2027-12-30")
	interval := int32(10)
	end := obDate(t, "2028-01-15")
	wantDatePtr(t, obligations.OccurrenceDueOn(start, models.RecurrenceCustomDays, &interval, 1, nil), "2028-01-09")
	if got := obligations.OccurrenceDueOn(start, models.RecurrenceCustomDays, &interval, 2, &end); got != nil {
		t.Fatalf("expected nil after end, got %v", *got)
	}
	if got := obligations.OccurrenceDueOn(start, models.RecurrenceNone, nil, 1, nil); got != nil {
		t.Fatalf("expected nil for none, got %v", *got)
	}
	if got := obligations.OccurrenceDueOn(start, models.RecurrenceCustomDays, nil, 1, nil); got != nil {
		t.Fatalf("expected nil without interval, got %v", *got)
	}
}

func TestDayCountsCrossMonthYearAndLeapBoundaries(t *testing.T) {
	t.Parallel()

	if got := obligations.DaysBetween(obDate(t, "2027-02-27"), obDate(t, "2027-03-01")); got != 2 {
		t.Fatalf("got %d, want 2", got)
	}
	if got := obligations.DaysBetween(obDate(t, "2028-02-28"), obDate(t, "2028-03-01")); got != 2 {
		t.Fatalf("got %d, want 2", got)
	}
	if got := obligations.DaysBetween(obDate(t, "2027-12-31"), obDate(t, "2028-01-01")); got != 1 {
		t.Fatalf("got %d, want 1", got)
	}
	if got := obligations.DaysBetween(obDate(t, "2028-03-01"), obDate(t, "2028-02-28")); got != -2 {
		t.Fatalf("got %d, want -2", got)
	}
}

func TestOnlyTheTightestLeadTimeApplies(t *testing.T) {
	t.Parallel()

	due := obDate(t, "2027-03-10")
	if got := obligations.AlertSlot(due, obDate(t, "2027-01-01"), defaultObligationLeads); got != nil {
		t.Fatalf("68 days out: got %v, want nil", *got)
	}
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-02-08"), defaultObligationLeads), 30, "30 days out")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-02-20"), defaultObligationLeads), 30, "18 days out")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-02-25"), defaultObligationLeads), 15, "13 days out")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-03-03"), defaultObligationLeads), 7, "7 days out")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-03-09"), defaultObligationLeads), 1, "1 day out")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-03-10"), defaultObligationLeads), 0, "due day")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-03-05"), []int64{30, 15, 7, 1}), 7, "5 days out")
}

func TestOverdueObligationsAlertOncePerWeek(t *testing.T) {
	t.Parallel()

	due := obDate(t, "2027-03-10")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-03-11"), defaultObligationLeads), -1, "day 1 overdue")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-03-17"), defaultObligationLeads), -1, "day 7 overdue")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-03-18"), defaultObligationLeads), -2, "day 8 overdue")
	wantSlotPtr(t, obligations.AlertSlot(due, obDate(t, "2027-04-14"), defaultObligationLeads), -5, "week 5 overdue")
}

func TestLeadTimesAreValidatedAndStoredAscending(t *testing.T) {
	t.Parallel()

	got, err := obligations.ParseLeadDays("30, 15,7,1,7")
	if err != nil || !slices.Equal(got, defaultObligationLeads) {
		t.Fatalf("got %v, err=%v", got, err)
	}
	for _, bad := range []string{"0", "91", "abc", "", "1,2,3,4,5,6,7"} {
		if _, err := obligations.ParseLeadDays(bad); err == nil {
			t.Fatalf("expected error for %q", bad)
		}
	}
}

func TestCSVCellsNeutraliseFormulas(t *testing.T) {
	t.Parallel()

	if got := exportguard.Cell(`=HYPERLINK("x")`); !strings.Contains(got, "'=HYPERLINK") {
		t.Fatalf("expected formula quote, got %q", got)
	}
	if got := exportguard.Cell("Renovação"); got != `"Renovação"` {
		t.Fatalf("got %q, want %q", got, `"Renovação"`)
	}
}
