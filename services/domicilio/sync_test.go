package domicilio

import (
	"testing"
	"time"

	"go.laravel.com/date"
)

func TestWindowsAreAtMostSevenDaysAndOverlapTheWatermark(t *testing.T) {
	t.Parallel()
	today := date.Date{Year: 2027, Month: time.March, Day: 20}
	first := Windows(nil, today)
	if len(first) == 0 || first[0].From != (date.Date{Year: 2027, Month: time.January, Day: 19}) || first[len(first)-1].To != today {
		t.Fatalf("first windows = %+v", first)
	}
	wm := date.Date{Year: 2027, Month: time.March, Day: 19}
	want := []ListQuery{
		{From: date.Date{Year: 2027, Month: time.March, Day: 5}, To: date.Date{Year: 2027, Month: time.March, Day: 11}},
		{From: date.Date{Year: 2027, Month: time.March, Day: 12}, To: date.Date{Year: 2027, Month: time.March, Day: 18}},
		{From: date.Date{Year: 2027, Month: time.March, Day: 19}, To: today},
	}
	if next := Windows(&wm, today); !slicesEqual(next, want) {
		t.Fatalf("got %+v, want %+v", next, want)
	}
}

func slicesEqual(a, b []ListQuery) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}

	return true
}
