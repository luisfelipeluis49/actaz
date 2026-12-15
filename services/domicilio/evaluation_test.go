package domicilio

import (
	"testing"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

func tjspRef() courtref.Ref {
	ref, _ := courtref.Parse("8.26")
	return ref
}

func evalCalendar() *deadlines.CourtCalendar {
	entries := []deadlines.LocalEntry{
		{Ref: deadlines.EntryRef{EntryKey: "quinta", Revision: 1}, Type: deadlines.EntryHoliday, StartsOn: d(2027, 3, 25), EndsOn: d(2027, 3, 25), Title: "Quinta-feira Santa"},
		{Ref: deadlines.EntryRef{EntryKey: "sexta", Revision: 1}, Type: deadlines.EntryHoliday, StartsOn: d(2027, 3, 26), EndsOn: d(2027, 3, 26), Title: "Sexta-feira da Paixão"},
	}

	return deadlines.NewCourtCalendar(entries, []int{2027})
}

func d(year int, month time.Month, day int) date.Date {
	return date.Date{Year: year, Month: month, Day: day}
}

func evalFacts(kind string, publicLaw bool, today date.Date) Facts {
	return Facts{
		CommunicationType: kind, PublicLaw: publicLaw, PortalStatus: models.DomicilioStatusInProgress,
		SentOn: d(2027, 3, 8), Today: today,
	}
}

func TestJ4APrivateCompanysCitationAlertsAfterThreeBusinessDays(t *testing.T) {
	t.Parallel()
	cal, court := evalCalendar(), tjspRef()
	if got := Decide(evalFacts(models.DomicilioTypeCitation, false, d(2027, 3, 11)), cal, court); got.Kind != DecisionWait {
		t.Fatalf("day 3 got %+v, want Wait", got)
	}
	dec := Decide(evalFacts(models.DomicilioTypeCitation, false, d(2027, 3, 12)), cal, court)
	if dec.Kind != DecisionCitationNotConfirmed || dec.AlertOn != d(2027, 3, 12) || dec.TaskDueOn != d(2027, 3, 16) {
		t.Fatalf("day 4 got %+v", dec)
	}
}

func TestJ4TheWindowSkipsCourtHolidays(t *testing.T) {
	t.Parallel()
	cal, court := evalCalendar(), tjspRef()
	f := evalFacts(models.DomicilioTypeCitation, false, d(2027, 3, 30))
	f.SentOn = d(2027, 3, 23)
	if got := Decide(f, cal, court); got.Kind != DecisionWait {
		t.Fatalf("Mar 30 got %+v, want Wait", got)
	}
	f.Today = d(2027, 3, 31)
	dec := Decide(f, cal, court)
	if dec.Kind != DecisionCitationNotConfirmed || dec.AlertOn != d(2027, 3, 31) || dec.TaskDueOn != d(2027, 4, 2) {
		t.Fatalf("Mar 31 got %+v", dec)
	}
}

func TestJ4AnEarlierDataFinalParaCienciaEndsTheWindow(t *testing.T) {
	t.Parallel()
	f := evalFacts(models.DomicilioTypeCitation, false, d(2027, 3, 11))
	due := d(2027, 3, 10)
	f.CienciaDueOn = &due
	dec := Decide(f, evalCalendar(), tjspRef())
	if dec.Kind != DecisionCitationNotConfirmed || dec.AlertOn != d(2027, 3, 11) {
		t.Fatalf("got %+v", dec)
	}
}

func TestJ5ConfirmedCitationsAndIntimationsUseTheCienciaDate(t *testing.T) {
	t.Parallel()
	cal, court, aware := evalCalendar(), tjspRef(), d(2027, 3, 8)
	cit := evalFacts(models.DomicilioTypeCitation, false, d(2027, 3, 9))
	cit.AwareOn, cit.PortalStatus = &aware, models.DomicilioStatusAware
	gotCit := Decide(cit, cal, court)
	if gotCit.Kind != DecisionDeadline || gotCit.Trigger != deadlines.ElectronicCitationConfirmed || gotCit.Date != d(2027, 3, 8) {
		t.Fatalf("citation = %+v", gotCit)
	}
	intim := evalFacts(models.DomicilioTypeIntimation, false, d(2027, 3, 9))
	intim.AwareOn = &aware
	gotInt := Decide(intim, cal, court)
	if gotInt.Kind != DecisionDeadline || gotInt.Trigger != deadlines.Intimation || gotInt.Date != d(2027, 3, 8) {
		t.Fatalf("intimation = %+v", gotInt)
	}
}

func TestJ5TacitAfterTenCalendarDaysForIntimationsAndPublicCitations(t *testing.T) {
	t.Parallel()
	cal, court := evalCalendar(), tjspRef()
	for _, tc := range []struct {
		kind string
		pub  bool
	}{{models.DomicilioTypeIntimation, false}, {models.DomicilioTypeCitation, true}} {
		if got := Decide(evalFacts(tc.kind, tc.pub, d(2027, 3, 18)), cal, court); got.Kind != DecisionWait {
			t.Fatalf("%+v wait = %+v", tc, got)
		}
		got := Decide(evalFacts(tc.kind, tc.pub, d(2027, 3, 19)), cal, court)
		if got.Kind != DecisionDeadline || got.Trigger != deadlines.TacitElectronic || got.Date != d(2027, 3, 8) {
			t.Fatalf("%+v tacit = %+v", tc, got)
		}
	}
	assertAutomaticPortalTacit(t, cal, court)
}

func assertAutomaticPortalTacit(t *testing.T, cal *deadlines.CourtCalendar, court courtref.Ref) {
	t.Helper()
	aware := d(2027, 3, 18)
	f := evalFacts(models.DomicilioTypeIntimation, false, d(2027, 3, 10))
	f.PortalStatus, f.AwareOn = models.DomicilioStatusAutomatic, &aware
	got := Decide(f, cal, court)
	if got.Kind != DecisionDeadline || got.Trigger != deadlines.TacitElectronic {
		t.Fatalf("automatic portal got %+v", got)
	}
}

func TestCancelledCommunicationsGiveNothing(t *testing.T) {
	t.Parallel()
	f := evalFacts(models.DomicilioTypeCitation, false, d(2027, 4, 30))
	f.PortalStatus = models.DomicilioStatusCancelled
	if got := Decide(f, evalCalendar(), tjspRef()); got.Kind != DecisionCancelled {
		t.Fatalf("got %+v, want Cancelled", got)
	}
}
