package deadlines

import (
	"cmp"
	"fmt"
	"slices"
	"strings"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"go.laravel.com/date"
)

// EntryRef identifies one revision of a calendar entry; stored in the
// calculation so later changes stay auditable.
type EntryRef struct {
	EntryKey string `json:"entry_key"`
	Revision int    `json:"revision"`
}

func compareEntryRefs(a, b EntryRef) int {
	return cmp.Or(cmp.Compare(a.EntryKey, b.EntryKey), cmp.Compare(a.Revision, b.Revision))
}

// EntryType is what a calendar entry does to a deadline.
type EntryType string

const (
	// EntryHoliday is a holiday declared by law or by the court (Art. 216 CPC).
	EntryHoliday EntryType = "holiday"
	// EntryNoCourtBusiness is "suspensão do expediente" (Art. 216 CPC).
	EntryNoCourtBusiness EntryType = "no_court_business"
	// EntryRecess is a court recess such as TJSP 01–06/01 and 20–31/12 (RITJSP
	// Art. 116 §2º), not the Art. 220 CPC suspension.
	EntryRecess EntryType = "recess"
	// EntryDeadlineSuspension is a court open with counting suspended.
	EntryDeadlineSuspension EntryType = "deadline_suspension"
	// EntryPartialHours is a court opened late or closed early (Art. 224 §1º).
	EntryPartialHours EntryType = "partial_hours"
	// EntrySystemUnavailability is a qualifying unavailability of the electronic
	// system (Art. 224 §1º CPC; Lei 11.419/2006, Art. 10 §2º).
	EntrySystemUnavailability EntryType = "system_unavailability"
)

// AllEntryTypes lists every type in display order.
var AllEntryTypes = []EntryType{
	EntryHoliday, EntryNoCourtBusiness, EntryRecess,
	EntryDeadlineSuspension, EntryPartialHours, EntrySystemUnavailability,
}

// Kind is the contract with the engine. Court-calendar holidays are court-only
// unless the entry is marked civil (see LocalEntry.kind), and court-only ones
// never extend an extrajudicial deadline (#98, item 2).
func (t EntryType) Kind() NonWorkingKind {
	return map[EntryType]NonWorkingKind{
		EntryHoliday:              CourtHoliday,
		EntryRecess:               CourtHoliday,
		EntryNoCourtBusiness:      NoForensicBusiness,
		EntryDeadlineSuspension:   DeadlineSuspension,
		EntryPartialHours:         PartialHours,
		EntrySystemUnavailability: SystemUnavailable,
	}[t]
}

// Label is the pt-BR name of the type.
func (t EntryType) Label() string {
	return map[EntryType]string{
		EntryHoliday:              "feriado",
		EntryNoCourtBusiness:      "sem expediente forense",
		EntryRecess:               "recesso forense",
		EntryDeadlineSuspension:   "suspensão de prazos",
		EntryPartialHours:         "expediente reduzido",
		EntrySystemUnavailability: "indisponibilidade do sistema",
	}[t]
}

// IsFullDayClosure reports a type that marks a full non-working day, used to
// tell a configured calendar year.
func (t EntryType) IsFullDayClosure() bool { return t.Kind().ExcludesDay() }

// precedence: lower wins when several entries cover one day: closures first,
// then suspensions, then boundary-only effects.
func (t EntryType) precedence() int {
	return slices.Index([]EntryType{
		EntryHoliday, EntryRecess, EntryNoCourtBusiness,
		EntryDeadlineSuspension, EntryPartialHours, EntrySystemUnavailability,
	}, t)
}

// outageThresholdMinutes is the 60-minute threshold (Res. CNJ 185/2013 Art. 11
// I; Res. CNJ 455/2022 Art. 8º I).
const outageThresholdMinutes = 60

// Outage is what is known about a system outage on one day (#98, item 6). Res.
// CNJ 185/2013 Art. 11: deadlines ending that day are extended when the outage
// exceeds 60 minutes between 6h and 23h, or occurs between 23h and 24h; a court
// act may also grant it.
type Outage struct {
	// DaytimeMinutes of outage between 06h and 23h, continuous or not.
	DaytimeMinutes int
	// LateNight is any outage between 23h and 24h.
	LateNight bool
	// ExtensionGranted: a court act (portaria, certidão) grants the extension.
	ExtensionGranted bool
}

func (o Outage) exceedsThreshold() bool { return o.DaytimeMinutes > outageThresholdMinutes }

// Qualifies is the "or" rule: a court act, or more than 60 minutes between 06h
// and 23h, or any outage between 23h and 24h.
func (o Outage) Qualifies() bool { return o.ExtensionGranted || o.exceedsThreshold() || o.LateNight }

// QualifiesOnlyUnderOrReading qualifies under Res. 185's "ou" but not under the
// "e" of Res. 455 Art. 8º's original text, and no act grants it.
func (o Outage) QualifiesOnlyUnderOrReading() bool {
	return o.Qualifies() && !o.ExtensionGranted && (!o.exceedsThreshold() || !o.LateNight)
}

// Describe is the pt-BR summary of the outage.
func (o Outage) Describe() string {
	parts := []string{fmt.Sprintf("%d min entre 6h e 23h", o.DaytimeMinutes)}
	if o.LateNight {
		parts = append(parts, "indisponibilidade entre 23h e 24h")
	}
	if o.ExtensionGranted {
		parts = append(parts, "ato do tribunal prorroga")
	}

	return strings.Join(parts, "; ")
}

// LocalEntry is one active entry revision, already filtered for the court, firm
// and records medium.
type LocalEntry struct {
	Ref        EntryRef
	Type       EntryType
	StartsOn   date.Date
	EndsOn     date.Date
	Title      string
	LegalBasis string
	// Outage is set for system_unavailability entries. Nil for other types and
	// for outage entries recorded before the fields existed, which keep their
	// effect: treated as "a court act grants the extension".
	Outage *Outage
	// CivilHoliday marks a holiday that is also a state or municipal civil
	// holiday: it extends extrajudicial substantive deadlines (Código Civil Art.
	// 132 §1º). False = court-only.
	CivilHoliday bool
}

func (e LocalEntry) kind() NonWorkingKind {
	if e.CivilHoliday && e.Type == EntryHoliday {
		return Holiday
	}

	return e.Type.Kind()
}

// TakesEffect reports whether the entry has any effect on a deadline. An outage
// that does not qualify has none.
func (e LocalEntry) TakesEffect() bool {
	return e.Type != EntrySystemUnavailability || e.Outage == nil || e.Outage.Qualifies()
}

func (e LocalEntry) outageOrOnly() bool {
	return e.Type == EntrySystemUnavailability && e.Outage != nil && e.Outage.QualifiesOnlyUnderOrReading()
}

func (e LocalEntry) covers(d date.Date) bool { return !d.Before(e.StartsOn) && !d.After(e.EndsOn) }

func (e LocalEntry) intersects(from, to date.Date) bool {
	return !e.StartsOn.After(to) && !from.After(e.EndsOn)
}

// CourtCalendar is the calendar for one court: national days from code, plus
// the court's (and firm's) entries. It is an in-memory snapshot (#25): the
// database loader builds it before calling the engine, so the engine stays
// pure.
type CourtCalendar struct {
	entries         []LocalEntry
	coveredYears    map[int]bool
	recordsSpecific []LocalEntry
}

// NewCourtCalendar builds the snapshot. coveredYears are the years whose court
// calendar is known to be complete.
func NewCourtCalendar(entries []LocalEntry, coveredYears []int) *CourtCalendar {
	years := map[int]bool{}
	for _, year := range coveredYears {
		years[year] = true
	}

	return &CourtCalendar{entries: entries, coveredYears: years}
}

// WithRecordsSpecific adds entries limited to electronic or physical records.
// They are not applied while the case's medium is unknown (the conservative
// direction) and are reported in a warning instead.
func (c *CourtCalendar) WithRecordsSpecific(entries []LocalEntry) *CourtCalendar {
	c.recordsSpecific = entries

	return c
}

// CoveredYears are the years known to be complete, ascending.
func (c *CourtCalendar) CoveredYears() []int {
	years := make([]int, 0, len(c.coveredYears))
	for year := range c.coveredYears {
		years = append(years, year)
	}
	slices.Sort(years)

	return years
}

// Calculate runs the engine with this calendar and adds the coverage warnings
// only a per-court calendar can know.
func (c *CourtCalendar) Calculate(req Request) (Calculation, error) {
	calc, err := Calculate(req, c)
	if err != nil {
		return Calculation{}, err
	}
	c.coverageWarnings(req, &calc)

	return calc, nil
}

// Reason implements Calendar.
func (c *CourtCalendar) Reason(court courtref.Ref, d date.Date) (Reason, bool) {
	national, hasNational := National{}.Reason(court, d)
	if hasNational && national.Kind.ExcludesDay() {
		return national, true
	}
	best, ok := c.strongest(d)
	if !ok {
		return national, hasNational
	}

	return best.reason(), true
}

// strongest picks the entry that wins on a day. On a tie (a court-wide holiday
// and a civil holiday of the unit), the civil one wins, so an extrajudicial
// deadline is extended where the day is a civil holiday (Código Civil Art. 132
// §1º).
func (c *CourtCalendar) strongest(d date.Date) (LocalEntry, bool) {
	var best LocalEntry
	found := false
	for _, entry := range c.entries {
		if !entry.covers(d) || !entry.TakesEffect() {
			continue
		}
		if !found || entry.rank() < best.rank() {
			best, found = entry, true
		}
	}

	return best, found
}

func (e LocalEntry) rank() int {
	rank := e.Type.precedence() * 2
	if !e.CivilHoliday {
		rank++
	}

	return rank
}

func (e LocalEntry) reason() Reason {
	label := e.Type.Label()
	if e.kind() == Holiday && e.Type == EntryHoliday {
		label = "feriado civil"
	}

	return Reason{Kind: e.kind(), Description: label + " — " + e.Title, LegalBasis: e.LegalBasis}
}

// HasLocalCalendar implements Calendar.
func (c *CourtCalendar) HasLocalCalendar(courtref.Ref) bool { return len(c.coveredYears) > 0 }

// EntryRefs implements Calendar.
func (c *CourtCalendar) EntryRefs(_ courtref.Ref, from, to date.Date) []EntryRef {
	var refs []EntryRef
	for _, entry := range c.entries {
		if entry.intersects(from, to) {
			refs = append(refs, entry.Ref)
		}
	}
	slices.SortFunc(refs, compareEntryRefs)

	return slices.CompactFunc(refs, func(a, b EntryRef) bool { return a == b })
}
