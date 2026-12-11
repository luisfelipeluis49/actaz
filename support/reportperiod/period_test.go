package reportperiod_test

import (
	"testing"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/reportperiod"
)

var june = date.Date{Year: 2026, Month: time.June, Day: 1}

func text(s string) *string { return &s }

func TestTheDefaultIsTheTwelveMonthsEndingInTheCurrentMonth(t *testing.T) {
	period, errs := reportperiod.Parse(nil, nil, june)

	if len(errs) != 0 || period.De() != "2025-07" || period.Ate() != "2026-06" || period.Until != (date.Date{Year: 2026, Month: time.July, Day: 1}) {
		t.Errorf("period %+v errors %v", period, errs)
	}
}

func TestAYearEndRollsOverToTheNextYear(t *testing.T) {
	period, errs := reportperiod.Parse(text("2026-01"), text("2026-12"), june)

	if len(errs) != 0 || period.Until != (date.Date{Year: 2027, Month: time.January, Day: 1}) {
		t.Errorf("period %+v errors %v", period, errs)
	}
}

func TestBadMonthsAndSpansAreRefusedInPtBr(t *testing.T) {
	cases := map[string][2]*string{
		"ate": {text("2026-01"), text("2025-12")}, "de": {text("2020-01"), text("2026-06")},
	}
	for field, in := range cases {
		if _, errs := reportperiod.Parse(in[0], in[1], june); len(errs) != 1 || errs[0].Field != field {
			t.Errorf("%s: errors %v", field, errs)
		}
	}
	if _, errs := reportperiod.Parse(text("junho"), text("2026-13"), june); len(errs) != 2 {
		t.Errorf("unparsable months: errors %v", errs)
	}
}
