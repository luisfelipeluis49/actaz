package agenda

import (
	"context"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/zone"
)

const (
	defaultListDays = 30
	maxRangeDays    = 366
)

// Today is today's date in São Paulo, from the application's clock.
func Today(ctx context.Context) date.Date { return date.TodayIn(ctx, zone.Location) }

// WeekOf returns the Monday and the Sunday of the week that holds anchor.
func WeekOf(anchor date.Date) (date.Date, date.Date) {
	offset := (int(anchor.Weekday()) + 6) % 7
	start := anchor.AddDays(-offset)

	return start, start.AddDays(6)
}

// ListRange is the list view's range: from (or today) up to `to`, never before
// the start and never longer than 366 days; 30 days when `to` is missing.
func ListRange(from, to *date.Date, today date.Date) (date.Date, date.Date) {
	start := today
	if from != nil {
		start = *from
	}
	end := start.AddDays(defaultListDays)
	if to != nil {
		end = *to
	}
	if end.Before(start) {
		end = start
	}
	if longest := start.AddDays(maxRangeDays); end.After(longest) {
		end = longest
	}

	return start, end
}

// DayStart is the first instant of a local day, in UTC.
func DayStart(day date.Date) time.Time {
	return day.In(zone.Location).UTC()
}
