// Package businessday decides which days an office act (a CRM reminder, a
// proposal validity) may land on: Monday to Friday and not a national
// holiday. Court calendars, Lei 5.010/1966 art. 62 days and court suspensions
// do not apply because a reminder is an office act, not a court filing (owner
// decision on issue #36). Dates are civil dates carried as UTC midnights; every
// entry point reads the wall-clock year, month and day of its argument and
// ignores its time zone, so a São Paulo timestamp and a UTC midnight on the
// same calendar day give the same answer.
//
// Good Friday, Carnival and Corpus Christi are intentionally NOT holidays here:
// they are movable, have no national statute (they are optional points or
// state and municipal holidays), and the owner chose the fixed national list
// of Lei 662/1949, Lei 6.802/1980 and Lei 14.759/2023 only.
package businessday

import (
	"strconv"
	"time"
)

// holiday is a fixed-date national holiday and its legal basis.
type holiday struct {
	month time.Month
	day   int
	name  string
	law   string
}

const lei662 = "Lei 662/1949, Art. 1º (redação da Lei 10.607/2002)"

var nationalHolidays = []holiday{
	{time.January, 1, "Confraternização Universal", lei662},
	{time.April, 21, "Tiradentes", lei662},
	{time.May, 1, "Dia do Trabalho", lei662},
	{time.September, 7, "Independência do Brasil", lei662},
	{time.October, 12, "Nossa Senhora Aparecida", "Lei 6.802/1980, Art. 1º"},
	{time.November, 2, "Finados", lei662},
	{time.November, 15, "Proclamação da República", lei662},
	{time.December, 25, "Natal", lei662},
}

// zumbiFirstYear is the first year of the 20/11 holiday: Lei 14.759/2023 took
// effect on publication (DOU 22/12/2023).
const zumbiFirstYear = 2024

// civil is the calendar day of date as a UTC midnight, whatever its zone.
func civil(date time.Time) time.Time {
	return Date(date.Year(), date.Month(), date.Day())
}

// Date builds a civil date.
func Date(year int, month time.Month, day int) time.Time {
	return time.Date(year, month, day, 0, 0, 0, 0, time.UTC)
}

// Parse reads a YYYY-MM-DD civil date.
func Parse(text string) (time.Time, error) {
	return time.Parse(time.DateOnly, text)
}

// NationalHoliday returns the name of the national holiday on date, if any.
func NationalHoliday(date time.Time) (string, bool) {
	date = civil(date)
	for _, h := range nationalHolidays {
		if date.Month() == h.month && date.Day() == h.day {
			return h.name, true
		}
	}

	if date.Month() == time.November && date.Day() == 20 && date.Year() >= zumbiFirstYear {
		return "Dia Nacional de Zumbi e da Consciência Negra", true
	}

	return "", false
}

// IsBusinessDay is Monday to Friday and not a national holiday.
func IsBusinessDay(date time.Time) bool {
	date = civil(date)
	if date.Weekday() == time.Saturday || date.Weekday() == time.Sunday {
		return false
	}

	_, holiday := NationalHoliday(date)

	return !holiday
}

// searchDays bounds OnOrAfter. The table holds fixed single-day holidays, so no
// fortnight can be free of business days.
const searchDays = 14

// OnOrAfter is the date itself when it is a business day, otherwise the next,
// as a UTC midnight. It panics if no business day shows up within searchDays
// days: that can only mean the holiday table is broken, and returning a
// non-business day silently would put a wrong deadline in front of a lawyer.
func OnOrAfter(date time.Time) time.Time {
	day := civil(date)
	for range searchDays {
		if IsBusinessDay(day) {
			return day
		}

		day = day.AddDate(0, 0, 1)
	}

	panic("businessday: no business day within " + strconv.Itoa(searchDays) + " days (holiday table broken)")
}
