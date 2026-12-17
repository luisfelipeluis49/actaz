// Package collectiondates holds the date rules of finance collection reminders:
// the default offsets and the national business-day calendar (Rust
// finance_collection::{DEFAULT_REMINDER_OFFSETS, next_reminder_date, next_send_slot}).
package collectiondates

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/businessday"
)

// DefaultReminderOffsets are the days around the due date at which a receivable is reminded.
var DefaultReminderOffsets = []int16{-2, 3, 7, 15, 30}

// reminderSearchDays bounds the search for a business day.
const reminderSearchDays = 14

const (
	openingHour  = 8
	closingHour  = 18
	defaultHour  = 9
	defaultStart = 0
)

// NationalBusinessDay is Monday to Friday and not a national holiday.
func NationalBusinessDay(d date.Date) bool {
	return businessday.IsBusinessDay(d.In(utc))
}

// NextReminderDate is d when it is a business day, otherwise the next business day (within 14 days).
func NextReminderDate(d date.Date) date.Date {
	for range reminderSearchDays {
		if NationalBusinessDay(d) {
			return d
		}
		d = d.AddDays(1)
	}

	return d
}

// NextSendSlot moves a send time into the 08:00-18:00 business window: before opening it waits for 09:00, after
// closing it moves to 09:00 of the next business day.
func NextSendSlot(d date.Date, hour, minute int) (date.Date, int, int) {
	if NationalBusinessDay(d) {
		if hour < openingHour {
			return d, defaultHour, defaultStart
		}
		if hour < closingHour || (hour == closingHour && minute == 0) {
			return d, hour, minute
		}
		d = d.AddDays(1)
	}

	return NextReminderDate(d), defaultHour, defaultStart
}
