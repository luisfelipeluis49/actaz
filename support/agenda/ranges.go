package agenda

import (
	"context"
	"time"

	"go.laravel.com/date"
)

// Timezone is the firm's local time: every agenda date and time is shown in it
// while storage stays in UTC.
const Timezone = "America/Sao_Paulo"

const (
	defaultListDays = 30
	maxRangeDays    = 366
)

// Location is the São Paulo zone (time/tzdata is linked in by the framework).
func Location() *time.Location {
	loc, err := time.LoadLocation(Timezone)
	if err != nil {
		return time.UTC
	}

	return loc
}

// Today is today's date in São Paulo, from the application's clock.
func Today(ctx context.Context) date.Date { return date.TodayIn(ctx, Location()) }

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
	return day.In(Location()).UTC()
}
