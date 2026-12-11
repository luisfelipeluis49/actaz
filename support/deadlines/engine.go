package deadlines

import (
	"fmt"
	"slices"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"go.laravel.com/date"
)

// Calculate computes a deadline. Deterministic: the same request and calendar
// always give the same result.
func Calculate(req Request, cal Calendar) (Calculation, error) {
	if req.Length <= 0 || req.Length > MaxLength {
		return Calculation{}, ErrInvalidLength
	}
	if req.Alternate == nil {
		return calculateSingle(req, cal)
	}
	if req.Kind != Procedural || !req.TriggerKind.IsGazette() || !req.Alternate.Kind.IsPortal() {
		return Calculation{}, ErrInvalidAlternateTrigger
	}

	return calculateBothChannels(req, cal)
}

func calculateBothChannels(req Request, cal Calendar) (Calculation, error) {
	primaryReq := req
	primaryReq.Alternate = nil
	alternateReq := primaryReq
	alternateReq.TriggerKind = req.Alternate.Kind
	alternateReq.TriggerDate = req.Alternate.Date

	primary, err := calculateSingle(primaryReq, cal)
	if err != nil {
		return Calculation{}, err
	}
	alternate, err := calculateSingle(alternateReq, cal)
	if err != nil {
		return Calculation{}, err
	}

	return adoptEarlierChannel(primaryReq, primary, alternateReq, alternate), nil
}

// adoptEarlierChannel keeps the earlier fatal date (Tema 1.180 STJ × Res. CNJ
// 455/2022) and shows the other in a warning with the text decided in #81
// round 2. On a tie the DJEN calculation is kept.
func adoptEarlierChannel(primaryReq Request, primary Calculation, alternateReq Request, alternate Calculation) Calculation {
	adopted := ChannelPrimary
	if alternate.FatalDate.Before(primary.FatalDate) {
		adopted = ChannelAlternate
	}
	channels := compareChannels(adopted, primaryReq, primary, alternateReq, alternate)
	chosen, other := primary, alternate
	if adopted == ChannelAlternate {
		chosen, other = alternate, primary
	}
	chosen.CalendarEntries = mergeEntryRefs(chosen.CalendarEntries, other.CalendarEntries)
	chosen.warn("duplicate_channels", fmt.Sprintf(
		"Duplicidade de canais (Tema 1.180 STJ × Res. CNJ 455/2022): data mais cedo adotada (%s). "+
			"Data pelo outro canal: %s. Conferir certidão nos autos.",
		formatDateBR(chosen.FatalDate), formatDateBR(other.FatalDate)))
	chosen.Channels = &channels

	return chosen
}

func compareChannels(adopted AdoptedChannel, pr Request, p Calculation, ar Request, a Calculation) ChannelComparison {
	return ChannelComparison{
		Adopted:              adopted,
		PrimaryTriggerKind:   pr.TriggerKind,
		PrimaryTriggerDate:   pr.TriggerDate,
		PrimaryFatalDate:     p.FatalDate,
		AlternateTriggerKind: ar.TriggerKind,
		AlternateTriggerDate: ar.TriggerDate,
		AlternateFatalDate:   a.FatalDate,
	}
}

func mergeEntryRefs(a, b []EntryRef) []EntryRef {
	merged := slices.Concat(a, b)
	slices.SortFunc(merged, compareEntryRefs)

	return slices.CompactFunc(merged, func(x, y EntryRef) bool { return x == y })
}

func calculateSingle(req Request, cal Calendar) (Calculation, error) {
	calc, err := dispatch(req, cal)
	if err != nil {
		return Calculation{}, err
	}
	calendarWarnings(req, cal, &calc)
	superiorCourtWarnings(req, &calc)
	from, to := calculationWindow(req, calc)
	calc.CalendarEntries = cal.EntryRefs(req.Court, from, to)
	if calc.CalendarEntries == nil {
		calc.CalendarEntries = []EntryRef{}
	}

	return calc, nil
}

func dispatch(req Request, cal Calendar) (Calculation, error) {
	switch {
	case req.TriggerKind == BackwardFromEvent:
		return calculateBackward(req, cal)
	case req.Kind == Procedural:
		return calculateProcedural(req, cal)
	default:
		return calculateSubstantive(req, cal)
	}
}

// calculationWindow is the first and last day a calculation looked at: the
// trigger, every trail step and the fatal date. Backward deadlines end before
// their trigger, so both ends are taken as min and max.
func calculationWindow(req Request, calc Calculation) (date.Date, date.Date) {
	from, to := req.TriggerDate, req.TriggerDate
	widen := func(d date.Date) {
		from, to = earlier(from, d), later(to, d)
	}
	widen(calc.StartDate)
	widen(calc.FatalDate)
	for _, step := range calc.Trail {
		widen(step.Date)
	}

	return from, to
}

// SoftTarget walks back offset business days from the fatal date; never later
// than the fatal date (the internal target). The boolean says the target was
// held at the floor.
func SoftTarget(fatal date.Date, offset int, floor date.Date, court courtref.Ref, cal Calendar) (date.Date, bool, error) {
	d := fatal
	for walked, remaining := 0, offset; remaining > 0; {
		var err error
		if d, err = previousDay(d); err != nil || walked >= maxWalkDays {
			return fatal, false, ErrDateOutOfRange
		}
		walked++
		if !IsExcluded(cal, court, d) {
			remaining--
		}
	}
	if d.Before(floor) {
		return earlier(floor, fatal), true, nil
	}

	return d, false, nil
}

// IsExcluded reports whether the calendar excludes a day from business-day
// counting (weekend, holiday, no forensic business).
func IsExcluded(cal Calendar, court courtref.Ref, d date.Date) bool {
	reason, ok := cal.Reason(court, d)

	return ok && reason.Kind.ExcludesDay()
}

// AddBusinessDays adds n business days to d (UI horizons such as "next 5
// business days"; not for fatal dates).
func AddBusinessDays(cal Calendar, court courtref.Ref, d date.Date, n int) (date.Date, error) {
	for walked, remaining := 0, n; remaining > 0; {
		var err error
		if d, err = nextDay(d); err != nil || walked >= maxWalkDays {
			return d, ErrDateOutOfRange
		}
		walked++
		if !IsExcluded(cal, court, d) {
			remaining--
		}
	}

	return d, nil
}

func formatDateBR(d date.Date) string {
	return fmt.Sprintf("%02d/%02d/%04d", d.Day, int(d.Month), d.Year)
}

// FormatDateBR writes a date as dd/mm/yyyy.
func FormatDateBR(d date.Date) string { return formatDateBR(d) }

func earlier(a, b date.Date) date.Date {
	if b.Before(a) {
		return b
	}

	return a
}

func later(a, b date.Date) date.Date {
	if b.After(a) {
		return b
	}

	return a
}

func nextDay(d date.Date) (date.Date, error) { return shiftDays(d, 1) }

func previousDay(d date.Date) (date.Date, error) { return shiftDays(d, -1) }

func plusDays(d date.Date, days int) (date.Date, error) { return shiftDays(d, days) }

func shiftDays(d date.Date, days int) (date.Date, error) {
	moved := d.AddDays(days)
	if moved.Year > maxYear || moved.Year < minYear {
		return d, ErrDateOutOfRange
	}

	return moved, nil
}
