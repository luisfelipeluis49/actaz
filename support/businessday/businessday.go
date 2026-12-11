// Package businessday decides which days an office act (a CRM reminder, a
// proposal validity) may land on: Monday to Friday and not a national
// holiday. Court calendars, Lei 5.010/1966 art. 62 days and court suspensions
// do not apply because a reminder is an office act, not a court filing (owner
// decision on issue #36). Dates are civil dates carried as UTC midnights.
package businessday

import "time"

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
	if date.Weekday() == time.Saturday || date.Weekday() == time.Sunday {
		return false
	}

	_, holiday := NationalHoliday(date)

	return !holiday
}

// OnOrAfter is the date itself when it is a business day, otherwise the next.
func OnOrAfter(date time.Time) time.Time {
	day := date
	// A fortnight always holds a business day; the bound guards a broken table...
	for range 14 {
		if IsBusinessDay(day) {
			return day
		}

		day = day.AddDate(0, 0, 1)
	}

	return day
}
