package stallperiods_test

import (
	"slices"
	"testing"
	"time"

	"go.laravel.com/date"

	sp "github.com/luisfelipeluis49/actaz/support/stallperiods"
)

func d(y int, m time.Month, day int) date.Date { return date.Date{Year: y, Month: m, Day: day} }

func ptr[T any](v T) *T { return &v }

func knowledge() sp.Facts {
	return sp.Facts{Status: "active", Judicial: true, Phase: "knowledge", OpenedOn: ptr(d(2024, 1, 10))}
}

func enforcement(kind string, milestone date.Date, years *int) sp.Facts {
	f := knowledge()
	f.Phase, f.EnforcementKind, f.UnsuccessfulAttemptKnownOn, f.PrescriptionYears = "enforcement", kind, &milestone, years

	return f
}

// only is the stage and legal date of the alert of kind, or "" when there is none.
func only(alerts []sp.Alert, kind string) (string, date.Date) {
	for _, a := range alerts {
		if a.Kind == kind {
			return a.Stage, a.LegalDate
		}
	}

	return "", date.Date{}
}

func stageOf(t *testing.T, f sp.Facts, last *date.Date, today date.Date, kind string) string {
	t.Helper()
	stage, _ := only(sp.Alerts(f, last, today), kind)

	return stage
}

func TestYearsEndOnTheSameDayNumberOrTheNextDayWhenItIsMissing(t *testing.T) {
	cases := []struct {
		from  date.Date
		years int
		want  date.Date
	}{
		{d(2027, 3, 8), 1, d(2028, 3, 8)},
		{d(2028, 2, 29), 1, d(2029, 3, 1)},
		{d(2028, 2, 29), 4, d(2032, 2, 29)},
	}
	for _, c := range cases {
		if got := sp.AddYears(c.from, c.years); got != c.want {
			t.Errorf("AddYears(%v, %d) = %v, want %v", c.from, c.years, got, c.want)
		}
	}
}

func TestArt485IiAlertsAt300And365DaysWithoutMovementInTheKnowledgePhase(t *testing.T) {
	last := d(2025, 6, 1)
	at := func(n int) date.Date { return sp.AddDays(last, n) }
	for days, want := range map[int]string{299: "", 300: "300", 364: "300", 365: "365"} {
		if got := stageOf(t, knowledge(), &last, at(days), sp.KindStalledYear); got != want {
			t.Errorf("day %d: stage %q, want %q", days, got, want)
		}
	}
	if _, legal := only(sp.Alerts(knowledge(), &last, at(300)), sp.KindStalledYear); legal != d(2026, 6, 1) {
		t.Errorf("legal date %v, want 2026-06-01", legal)
	}
}

func TestArt485IiNeedsAnActiveJudicialCaseInTheKnowledgePhase(t *testing.T) {
	last, today := d(2025, 1, 1), d(2026, 6, 1)
	noPhase, appeal, suspended, extra := knowledge(), knowledge(), knowledge(), knowledge()
	noPhase.Phase, appeal.Phase, suspended.Status, extra.Judicial = "", "appeal", "suspended", false
	for _, f := range []sp.Facts{noPhase, appeal, suspended, extra} {
		if got := sp.Alerts(f, &last, today); len(got) != 0 {
			t.Errorf("%+v: got alerts %v", f, got)
		}
	}
}

func TestArt485IiiAlertsAt20And30DaysOfAPendingPlaintiffAct(t *testing.T) {
	f := knowledge()
	f.PlaintiffPendingSince = ptr(d(2026, 5, 1))
	movement := ptr(d(2026, 5, 30))
	if got := stageOf(t, f, movement, d(2026, 5, 20), sp.KindAbandonment); got != "" {
		t.Errorf("day 19: stage %q", got)
	}
	if stage, legal := only(sp.Alerts(f, movement, d(2026, 5, 21)), sp.KindAbandonment); stage != "20" || legal != d(2026, 5, 31) {
		t.Errorf("day 20: %q %v", stage, legal)
	}
	if got := stageOf(t, f, movement, d(2026, 5, 31), sp.KindAbandonment); got != "30" {
		t.Errorf("day 30: stage %q", got)
	}
}

func TestTheIssueExampleMilestone08032027(t *testing.T) {
	dates := sp.EnforcementDates(enforcement(sp.EnforcementTax, d(2027, 3, 8), nil))
	if dates.SuspensionEnd != d(2028, 3, 8) || *dates.Prescription != d(2033, 3, 8) || dates.SuspensionWarning != d(2028, 2, 1) {
		t.Errorf("dates %+v", dates)
	}
}

func TestSuspensionAlertsAt330DaysAndAtOneYear(t *testing.T) {
	f := enforcement(sp.EnforcementExecution, d(2027, 3, 8), nil)
	for day, want := range map[date.Date]string{
		d(2028, 1, 31): "", d(2028, 2, 1): sp.StageSuspensionWarning,
		d(2028, 3, 7): sp.StageSuspensionWarning, d(2028, 3, 8): sp.StageSuspensionEnd,
	} {
		if got := stageOf(t, f, nil, day, sp.KindSuspension); got != want {
			t.Errorf("%v: stage %q, want %q", day, got, want)
		}
	}
	if _, legal := only(sp.Alerts(f, nil, d(2028, 2, 1)), sp.KindSuspension); legal != d(2028, 3, 8) {
		t.Errorf("legal date %v", legal)
	}
}

func TestPrescriptionAlertsAt180And90And30DaysBeforeOneYearPlusN(t *testing.T) {
	f := enforcement(sp.EnforcementSentence, d(2027, 3, 8), ptr(3))
	prescription := d(2031, 3, 8)
	for before, want := range map[int]string{181: "", 180: "180", 90: "90", 31: "90", 30: "30", 0: sp.StagePrescription} {
		if got := stageOf(t, f, nil, sp.AddDays(prescription, -before), sp.KindPrescription); got != want {
			t.Errorf("%d days before: stage %q, want %q", before, got, want)
		}
	}
}

func TestTaxEnforcementDefaultsToFiveYearsAndOthersNeedN(t *testing.T) {
	tax := enforcement(sp.EnforcementTax, d(2027, 3, 8), nil)
	tax.OpenedOn = nil
	if notes := sp.RegimeNotes(tax); len(notes) != 0 {
		t.Errorf("tax notes %v", notes)
	}
	execution := enforcement(sp.EnforcementExecution, d(2027, 3, 8), nil)
	if got := sp.EnforcementDates(tax).PrescriptionYears; *got != 5 {
		t.Errorf("tax years %d", *got)
	}
	if sp.EnforcementDates(execution).Prescription != nil || !slices.Contains(sp.RegimeNotes(execution), sp.NotePrescriptionYearsMissing) {
		t.Error("execution without N must have no prescription and a note")
	}
	if got := stageOf(t, execution, nil, d(2033, 3, 8), sp.KindPrescription); got != "" {
		t.Errorf("prescription stage %q", got)
	}
}

func TestEnforcementAlertsKeepRunningWhileTheCaseIsSuspendedOrArchived(t *testing.T) {
	for _, status := range []string{"active", "suspended", "archived"} {
		f := enforcement(sp.EnforcementTax, d(2027, 3, 8), nil)
		f.Status = status
		if got := stageOf(t, f, nil, d(2028, 3, 8), sp.KindSuspension); got == "" {
			t.Errorf("%s: no suspension alert", status)
		}
	}
	closed := enforcement(sp.EnforcementTax, d(2027, 3, 8), nil)
	closed.Status = "closed"
	if got := sp.Alerts(closed, nil, d(2028, 3, 8)); len(got) != 0 {
		t.Errorf("closed: %v", got)
	}
}

func TestArt921CasesStartedBeforeLei14195GetAWarningInsteadOfAlerts(t *testing.T) {
	f := enforcement(sp.EnforcementExecution, d(2027, 3, 8), ptr(5))
	f.OpenedOn = ptr(d(2021, 8, 26))
	if notes := sp.RegimeNotes(f); !slices.Equal(notes, []sp.Note{sp.NoteBeforeLei14195}) {
		t.Errorf("notes %v", notes)
	}
	if got := sp.Alerts(f, nil, d(2028, 3, 8)); len(got) != 0 {
		t.Errorf("alerts %v", got)
	}
	f.OpenedOn = ptr(d(2021, 8, 27))
	if len(sp.RegimeNotes(f)) != 0 || len(sp.Alerts(f, nil, d(2028, 3, 8))) == 0 {
		t.Error("the effective day itself is under the new regime")
	}
}

func TestTaxEnforcementIsNotAffectedByLei14195(t *testing.T) {
	f := enforcement(sp.EnforcementTax, d(2027, 3, 8), nil)
	f.OpenedOn = ptr(d(2019, 5, 2))
	if len(sp.RegimeNotes(f)) != 0 || len(sp.Alerts(f, nil, d(2028, 3, 8))) == 0 {
		t.Error("tax enforcement keeps its alerts")
	}
}

func TestAMissingStartDateStillAlertsButAsksForIt(t *testing.T) {
	f := enforcement(sp.EnforcementExecution, d(2027, 3, 8), ptr(5))
	f.OpenedOn = nil
	if notes := sp.RegimeNotes(f); !slices.Equal(notes, []sp.Note{sp.NoteOpenedOnMissing}) || len(sp.Alerts(f, nil, d(2028, 3, 8))) == 0 {
		t.Errorf("notes %v", notes)
	}
}

func TestNoMilestoneNoEnforcementAlerts(t *testing.T) {
	f := enforcement(sp.EnforcementTax, d(2027, 3, 8), nil)
	f.UnsuccessfulAttemptKnownOn = nil
	if got := sp.Alerts(f, nil, d(2035, 1, 1)); len(got) != 0 {
		t.Errorf("alerts %v", got)
	}
}
