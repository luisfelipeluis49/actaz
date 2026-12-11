package crmdates_test

import (
	"testing"
	"time"

	"github.com/luisfelipeluis49/actaz/support/businessday"
	"github.com/luisfelipeluis49/actaz/support/crmdates"
)

func day(t *testing.T, text string) time.Time {
	t.Helper()

	date, err := businessday.Parse(text)
	if err != nil {
		t.Fatal(err)
	}

	return date
}

func assertDates(t *testing.T, requested string, want ...string) {
	t.Helper()

	got := crmdates.FollowUpDates(day(t, requested))
	for i, text := range want {
		if !got[i].Equal(day(t, text)) {
			t.Fatalf("request %s: reminder %d = %s, want %s", requested, i, got[i].Format(time.DateOnly), text)
		}
	}
}

// CRM rule 7's own example: request 08/03/2027 (Monday) gives 10/03
// (Wednesday), 15/03 (Monday) and 23/03/2027 (Tuesday).
func TestRule7ExampleWithoutWeekends(t *testing.T) {
	t.Parallel()

	if day(t, "2027-03-08").Weekday() != time.Monday {
		t.Fatal("08/03/2027 must be a Monday")
	}

	assertDates(t, "2027-03-08", "2027-03-10", "2027-03-15", "2027-03-23")
}

// Rule 7: a send on a weekend goes out on the next business day (request
// 12/03/2027 gives 15/03, 19/03 and 29/03).
func TestRule7ExampleWithWeekends(t *testing.T) {
	t.Parallel()

	assertDates(t, "2027-03-12", "2027-03-15", "2027-03-19", "2027-03-29")
}

// Lei 662/1949 art. 1: Tiradentes (21/04/2027, a Wednesday) moves a reminder.
func TestNationalHolidayMovesTheReminder(t *testing.T) {
	t.Parallel()

	name, holiday := businessday.NationalHoliday(day(t, "2027-04-21"))
	if !holiday || name != "Tiradentes" || businessday.IsBusinessDay(day(t, "2027-04-21")) {
		t.Fatalf("Tiradentes must be a national holiday, got %q %v", name, holiday)
	}

	assertDates(t, "2027-04-19", "2027-04-22", "2027-04-26", "2027-05-04")
}

// New Year (Lei 662/1949 art. 1) moves D+2; the Lei 5.010/1966 art. 62 recess
// and CPC art. 220 bind courts only, so D+7 (06/01/2027) stays.
func TestNewYearMovesButCourtRecessDoesNot(t *testing.T) {
	t.Parallel()

	assertDates(t, "2026-12-30", "2027-01-04", "2027-01-06", "2027-01-14")
}

// Court calendars and religious days that are not national holidays do not
// count: Carnaval Monday (08/02/2027) and Good Friday (26/03/2027) stay.
func TestCourtAndReligiousDaysAreIgnored(t *testing.T) {
	t.Parallel()

	assertDates(t, "2027-02-06", "2027-02-08", "2027-02-15", "2027-02-22")
	assertDates(t, "2027-03-24", "2027-03-26", "2027-03-31", "2027-04-08")
}

// CC art. 132 §1: the Gemini validity examples and a deadline that lands on a
// weekday holiday.
func TestCcArt132GeminiValidityExamplesAndWeekdayHoliday(t *testing.T) {
	t.Parallel()

	for _, c := range []struct {
		sent string
		days int
		want string
	}{{"2027-03-08", 15, "2027-03-23"}, {"2027-04-01", 30, "2027-05-03"}, {"2027-04-20", 1, "2027-04-22"}} {
		got, err := crmdates.ValidUntil(day(t, c.sent), c.days)
		if err != nil || !got.Equal(day(t, c.want)) {
			t.Fatalf("%s+%d = %v (%v), want %s", c.sent, c.days, got, err, c.want)
		}

		if _, err := crmdates.ValidUntil(day(t, c.sent), 0); err == nil {
			t.Fatal("zero days must be refused")
		}
	}
}

// The validity limits are inclusive (1 and 3650); one past either side is
// refused with the message the proposal form shows.
func TestValidUntilBoundariesAndMessage(t *testing.T) {
	t.Parallel()

	sent := day(t, "2027-03-08")
	for _, days := range []int{1, crmdates.MaxValidityDays} {
		if _, err := crmdates.ValidUntil(sent, days); err != nil {
			t.Errorf("%d days must be accepted: %v", days, err)
		}
	}

	for _, days := range []int{-1, 0, crmdates.MaxValidityDays + 1} {
		if _, err := crmdates.ValidUntil(sent, days); err == nil {
			t.Errorf("%d days must be refused", days)
		}
	}

	if crmdates.ValidityMessage != "Informe a validade entre 1 e 3.650 dias." {
		t.Fatalf("message = %q", crmdates.ValidityMessage)
	}
}
