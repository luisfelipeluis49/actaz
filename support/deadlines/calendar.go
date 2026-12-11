package deadlines

import (
	"time"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"go.laravel.com/date"
)

// NonWorkingKind is why a day does not count.
type NonWorkingKind string

const (
	// Weekend is a Saturday or Sunday (Art. 216 CPC).
	Weekend NonWorkingKind = "weekend"
	// Holiday is a civil holiday declared by law for everyone, as the engine
	// knows it: the national holidays in code (Art. 216 CPC; Lei 662/1949). It
	// extends extrajudicial substantive deadlines (Código Civil Art. 132 §1º).
	Holiday NonWorkingKind = "holiday"
	// CourtHoliday only binds the courts: Lei 5.010/1966 Art. 62 days and
	// court-calendar holidays and recesses (#25). Same effect as Holiday on
	// procedural deadlines, but it never extends an extrajudicial substantive
	// deadline (#98, item 2).
	CourtHoliday NonWorkingKind = "court_holiday"
	// NoForensicBusiness is a day without forensic business (Art. 216 CPC).
	NoForensicBusiness NonWorkingKind = "no_forensic_business"
	// DeadlineSuspension is a court-ordered suspension of deadlines while the
	// court still works: counting stops, publication does not.
	DeadlineSuspension NonWorkingKind = "deadline_suspension"
	// PartialHours is a court opened late or closed early (Art. 224 §1º CPC):
	// counted mid-period, never a start or end day.
	PartialHours NonWorkingKind = "partial_hours"
	// SystemUnavailable is an unavailable electronic communication (Art. 224 §1º
	// CPC), treated like PartialHours.
	SystemUnavailable NonWorkingKind = "system_unavailable"
)

// ExcludesDay reports a day that is not a business day: excluded from counting
// and from "first business day" lookups (Arts. 216, 219 CPC).
func (k NonWorkingKind) ExcludesDay() bool {
	return k == Weekend || k == Holiday || k == CourtHoliday || k == NoForensicBusiness
}

// IsCivilNonWorking reports a weekend or a civil holiday: the only days that
// extend an extrajudicial substantive deadline (Código Civil Art. 132 §1º).
func (k NonWorkingKind) IsCivilNonWorking() bool { return k == Weekend || k == Holiday }

// StopsCounting reports a day not counted in a procedural deadline.
func (k NonWorkingKind) StopsCounting() bool { return k.ExcludesDay() || k == DeadlineSuspension }

// PostponesBoundary reports a business day that cannot be a start or end day
// (Art. 224 §1º CPC).
func (k NonWorkingKind) PostponesBoundary() bool { return k == PartialHours || k == SystemUnavailable }

// Reason says why one day is not a normal business day.
type Reason struct {
	Kind        NonWorkingKind
	Description string
	LegalBasis  string
}

// Calendar is the source of non-working days per court. The Art. 220 CPC recess
// is applied by the engine, not by calendars.
type Calendar interface {
	Reason(court courtref.Ref, d date.Date) (Reason, bool)
	// HasLocalCalendar reports whether local holidays and suspensions are
	// configured for the court.
	HasLocalCalendar(court courtref.Ref) bool
	// EntryRefs are the calendar entry revisions in force between from and to,
	// recorded in the calculation for audit (#25).
	EntryRefs(court courtref.Ref, from, to date.Date) []EntryRef
}

// National is the production calendar for courts without local entries:
// weekends, national holidays and the Lei 5.010/1966 Art. 62 days of the
// Justiça Federal and the higher courts.
type National struct{}

// Reason implements Calendar.
func (National) Reason(court courtref.Ref, d date.Date) (Reason, bool) {
	if reason, ok := nationalHoliday(d); ok {
		return reason, true
	}
	if court.ObservesFederalJusticeHolidays() {
		if reason, ok := federalJusticeHoliday(court, d); ok {
			return reason, true
		}
	}

	return weekend(d)
}

// HasLocalCalendar implements Calendar.
func (National) HasLocalCalendar(courtref.Ref) bool { return false }

// EntryRefs implements Calendar.
func (National) EntryRefs(courtref.Ref, date.Date, date.Date) []EntryRef { return nil }

// InRecess reports the Art. 220 CPC suspension: "Suspende-se o curso do prazo
// processual nos dias compreendidos entre 20 de dezembro e 20 de janeiro,
// inclusive."
func InRecess(d date.Date) bool {
	return (d.Month == time.December && d.Day >= 20) || (d.Month == time.January && d.Day <= 20)
}

// EasterSunday is the Gregorian Easter Sunday (Meeus–Jones–Butcher).
func EasterSunday(year int) date.Date {
	a, b, c := year%19, year/100, year%100
	d, e := b/4, b%4
	f := (b + 8) / 25
	g := (b - f + 1) / 3
	h := (19*a + b - d - g + 15) % 30
	i, k := c/4, c%4
	l := (32 + 2*e + 2*i - h - k) % 7
	m := (a + 11*h + 22*l) / 451
	month := (h + l - 7*m + 114) / 31
	day := (h+l-7*m+114)%31 + 1

	return date.Date{Year: year, Month: time.Month(month), Day: day}
}

// isWeekend is a Saturday or Sunday, whatever else the calendar says about the
// day (an Art. 62 day can mask a weekend).
func isWeekend(d date.Date) bool {
	day := d.Weekday()

	return day == time.Saturday || day == time.Sunday
}

func weekend(d date.Date) (Reason, bool) {
	label := map[time.Weekday]string{time.Saturday: "sábado", time.Sunday: "domingo"}[d.Weekday()]
	if label == "" {
		return Reason{}, false
	}

	return Reason{Kind: Weekend, Description: label, LegalBasis: "Art. 216 CPC"}, true
}

type holidayName struct{ name, basis string }

const lei662 = "Lei 662/1949, Art. 1º (redação da Lei 10.607/2002)"

var nationalHolidays = map[[2]int]holidayName{
	{1, 1}:   {"Confraternização Universal", lei662},
	{4, 21}:  {"Tiradentes", lei662},
	{5, 1}:   {"Dia do Trabalho", lei662},
	{9, 7}:   {"Independência do Brasil", lei662},
	{10, 12}: {"Nossa Senhora Aparecida", "Lei 6.802/1980, Art. 1º"},
	{11, 2}:  {"Finados", lei662},
	{11, 15}: {"Proclamação da República", lei662},
	{12, 25}: {"Natal", lei662},
}

// zumbiFirstYear: Lei 14.759/2023 took effect on publication (DOU 22/12/2023),
// so the first 20/11 holiday is in 2024.
const zumbiFirstYear = 2024

// nationalHoliday is Lei 662/1949, Art. 1º (redação da Lei 10.607/2002); Lei
// 6.802/1980; Lei 14.759/2023.
func nationalHoliday(d date.Date) (Reason, bool) {
	holiday, ok := nationalHolidays[[2]int{int(d.Month), d.Day}]
	if !ok && d.Month == time.November && d.Day == 20 && d.Year >= zumbiFirstYear {
		holiday, ok = holidayName{"Dia Nacional de Zumbi e da Consciência Negra", "Lei 14.759/2023, Art. 1º"}, true
	}
	if !ok {
		return Reason{}, false
	}

	return Reason{Kind: Holiday, Description: "feriado nacional — " + holiday.name, LegalBasis: holiday.basis}, true
}

var federalFixedDays = map[[2]int]string{
	{8, 11}: "Criação dos cursos jurídicos (11/08)",
	{11, 1}: "Todos os Santos (01/11)",
	{11, 2}: "Finados (02/11)",
	{12, 8}: "Dia da Justiça (08/12)",
}

// federalJusticeHoliday is Lei 5.010/1966, Art. 62 (inciso IV com redação da
// Lei 6.741/1979).
func federalJusticeHoliday(court courtref.Ref, d date.Date) (Reason, bool) {
	label := federalLabel(court)
	if (d.Month == time.December && d.Day >= 20) || (d.Month == time.January && d.Day <= 6) {
		return federal(label+" — 20/12 a 06/01", "Lei 5.010/1966, Art. 62, I"), true
	}
	if name, basis, ok := easterRelativeDay(d); ok {
		return federal(label+" — "+name, basis), true
	}
	name, ok := federalFixedDays[[2]int{int(d.Month), d.Day}]
	if !ok {
		return Reason{}, false
	}

	return federal(label+" — "+name, "Lei 5.010/1966, Art. 62, IV (redação da Lei 6.741/1979)"), true
}

func federalLabel(court courtref.Ref) string {
	if court.IsHigherCourt() {
		return "feriado forense (Lei 5.010/1966, Art. 62, inclusive nos Tribunais Superiores)"
	}

	return "feriado da Justiça Federal"
}

// easterRelativeDay is Semana Santa (Art. 62, II) and Carnaval (Art. 62, III).
func easterRelativeDay(d date.Date) (string, string, bool) {
	offset := EasterSunday(d.Year).DaysUntil(d)
	switch {
	case offset >= -4 && offset <= 0:
		return "Semana Santa", "Lei 5.010/1966, Art. 62, II", true
	case offset == -48 || offset == -47:
		return "Carnaval", "Lei 5.010/1966, Art. 62, III", true
	default:
		return "", "", false
	}
}

func federal(description, basis string) Reason {
	return Reason{Kind: CourtHoliday, Description: description, LegalBasis: basis}
}

// Fixture is an in-memory calendar for tests and previews: an optional base
// calendar plus explicit entries.
type Fixture struct {
	useNational   bool
	weekends      bool
	localCalendar bool
	entries       map[date.Date]Reason
}

// WeekendsOnly makes only weekends non-working; useful to isolate one rule.
func WeekendsOnly() *Fixture {
	return &Fixture{weekends: true, entries: map[date.Date]Reason{}}
}

// NationalFixture is the national calendar plus the entries added with With.
func NationalFixture() *Fixture {
	return &Fixture{useNational: true, weekends: true, entries: map[date.Date]Reason{}}
}

// With adds one non-working day.
func (f *Fixture) With(d date.Date, kind NonWorkingKind, description string) *Fixture {
	f.entries[d] = Reason{Kind: kind, Description: description, LegalBasis: "calendário de teste"}

	return f
}

// WithRange adds every day from..to inclusive.
func (f *Fixture) WithRange(from, to date.Date, kind NonWorkingKind, description string) *Fixture {
	for d := from; !d.After(to); d = d.AddDays(1) {
		f.With(d, kind, description)
	}

	return f
}

// WithLocalCalendar marks the calendar as covering local holidays, which
// removes the "calendar not configured" warning.
func (f *Fixture) WithLocalCalendar() *Fixture {
	f.localCalendar = true

	return f
}

// Reason implements Calendar.
func (f *Fixture) Reason(court courtref.Ref, d date.Date) (Reason, bool) {
	if entry, ok := f.entries[d]; ok {
		return entry, true
	}
	if f.useNational {
		return National{}.Reason(court, d)
	}
	if f.weekends {
		return weekend(d)
	}

	return Reason{}, false
}

// HasLocalCalendar implements Calendar.
func (f *Fixture) HasLocalCalendar(courtref.Ref) bool { return f.localCalendar }

// EntryRefs implements Calendar.
func (f *Fixture) EntryRefs(courtref.Ref, date.Date, date.Date) []EntryRef { return nil }
