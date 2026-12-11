package businessday_test

import (
	"testing"
	"time"

	"github.com/luisfelipeluis49/actaz/support/businessday"
)

// The package doc says these movable days are deliberately not holidays.
func TestGoodFridayCarnivalAndCorpusChristiAreBusinessDays(t *testing.T) {
	t.Parallel()

	for _, day := range []time.Time{
		businessday.Date(2026, time.April, 3), businessday.Date(2026, time.February, 17), businessday.Date(2026, time.June, 4),
	} {
		if !businessday.IsBusinessDay(day) {
			t.Errorf("%s must be a business day", day.Format(time.DateOnly))
		}
	}
}

// A timestamp in São Paulo and the UTC midnight of the same calendar day agree,
// and the result is always a UTC midnight.
func TestEntryPointsReadTheCalendarDayInAnyZone(t *testing.T) {
	t.Parallel()

	saoPaulo := time.FixedZone("BRT", -3*60*60)
	lateSaturday := time.Date(2026, time.December, 5, 23, 30, 0, 0, saoPaulo)

	if businessday.IsBusinessDay(lateSaturday) {
		t.Fatal("Saturday evening in São Paulo is not a business day")
	}

	if got, want := businessday.OnOrAfter(lateSaturday), businessday.Date(2026, time.December, 7); !got.Equal(want) || got.Location() != time.UTC {
		t.Fatalf("OnOrAfter = %v, want %v in UTC", got, want)
	}
}

func TestOnOrAfterSkipsAHolidayWeekend(t *testing.T) {
	t.Parallel()

	friday := businessday.Date(2026, time.December, 25)
	if got, want := businessday.OnOrAfter(friday), businessday.Date(2026, time.December, 28); !got.Equal(want) {
		t.Fatalf("OnOrAfter(Natal) = %v, want %v", got, want)
	}
}
