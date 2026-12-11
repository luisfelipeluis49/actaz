package calculators

import (
	"math"
	"time"
)

// InterestMode is how interest accrues.
type InterestMode string

// The two modes.
const (
	// Simple is P × r × days / 30.
	Simple InterestMode = "simple"
	// Compound is P × (1 + r)^(days / 30), the partial month pro-rated linearly.
	Compound InterestMode = "compound"
)

// Interest on principal over days at a monthly rate, rounded half-up to cents.
// Compound uses whole commercial months as the exponent and pro-rates the
// remaining days linearly on top, the reading recorded as TODO(legal) in ADR
// 0070. ok is false for negative days and for any overflow.
func Interest(principal, days int64, rate Ratio, mode InterestMode) (int64, bool) {
	if days < 0 {
		return 0, false
	}
	if mode == Simple {
		return simpleInterest(principal, days, rate)
	}

	return compoundInterest(principal, days, rate)
}

func simpleInterest(principal, days int64, rate Ratio) (int64, bool) {
	numerator := mul(mul(w(principal), w(int64(rate))), w(days))

	return toInt64(divRound(numerator, w(PPM*CommercialMonthDays)))
}

func compoundInterest(principal, days int64, rate Ratio) (int64, bool) {
	whole, remainder := days/CommercialMonthDays, days%CommercialMonthDays
	if whole > int64(^uint32(0)) {
		return 0, false
	}
	scaled := mul(w(int64(rate)), w(FactorScale/PPM))
	partial := add(w(FactorScale), divRound(mul(scaled, w(remainder)), w(CommercialMonthDays)))
	factor := divRound(mul(growth(rate, uint32(whole)), partial), w(FactorScale))
	total, ok := toInt64(divRound(mul(w(principal), factor), w(FactorScale)))
	if !ok {
		return 0, false
	}

	return total - principal, true
}

// MonthlyIndex is one user-entered monthly index value (the monthly percentage
// of an official index).
type MonthlyIndex struct {
	Year  int
	Month int
	Rate  Ratio
}

// IndexStep is one month of a correction.
type IndexStep struct {
	Year    int   `json:"year"`
	Month   int   `json:"month"`
	RatePPM int64 `json:"rate_ppm"`
	Before  int64 `json:"before"`
	After   int64 `json:"after"`
}

// CorrectionResult is a monetary correction plus interest.
type CorrectionResult struct {
	Principal       int64        `json:"principal"`
	Start           string       `json:"start"`
	End             string       `json:"end"`
	Steps           []IndexStep  `json:"steps"`
	Corrected       int64        `json:"corrected"`
	Correction      int64        `json:"correction"`
	Days            int64        `json:"days"`
	InterestMode    InterestMode `json:"interest_mode"`
	InterestRatePPM int64        `json:"interest_rate_ppm"`
	Interest        int64        `json:"interest"`
	Total           int64        `json:"total"`
}

type yearMonth struct{ year, month int }

func monthNumber(d time.Time) int64 { return int64(d.Year())*12 + int64(d.Month()) - 1 }

// ExpectedIndexMonths are the months that need an index value for a debt from
// start to end: every month after the start month, up to and including the end
// month. The start month's index is not applied (TODO(legal), ADR 0070).
func ExpectedIndexMonths(start, end time.Time) ([]yearMonth, error) {
	first, last := monthNumber(start)+1, monthNumber(end)
	if last-first+1 > MaxIndexMonths {
		return nil, Error{"end", "period"}
	}
	months := make([]yearMonth, 0, max(last-first+1, 0))
	for n := first; n <= last; n++ {
		months = append(months, yearMonth{int(n / 12), int(n%12) + 1})
	}

	return months, nil
}

// CorrectDebt corrects principal month by month with the index series, rounding
// half-up to cents after each month, then adds interest over the calendar days
// between start and end.
func CorrectDebt(principal int64, start, end time.Time, indices []MonthlyIndex, rate Ratio, mode InterestMode) (CorrectionResult, error) {
	principal, err := CheckAmount("principal", principal)
	if err == nil {
		rate, err = CheckMonthlyRate("interest_rate", rate)
	}
	if err != nil {
		return CorrectionResult{}, err
	}
	days, err := periodDays(start, end)
	if err != nil {
		return CorrectionResult{}, err
	}
	steps, err := indexSteps(principal, start, end, indices)
	if err != nil {
		return CorrectionResult{}, err
	}

	return finishCorrection(principal, start, end, days, steps, rate, mode)
}

func periodDays(start, end time.Time) (int64, error) {
	days := DaysBetween(start, end)
	if days < 0 {
		return 0, Error{"end", "order"}
	}
	if days > MaxPeriodDays {
		return 0, Error{"end", "period"}
	}

	return days, nil
}

// indexSteps applies the indices to principal, requiring exactly one per
// expected month.
func indexSteps(principal int64, start, end time.Time, indices []MonthlyIndex) ([]IndexStep, error) {
	expected, err := ExpectedIndexMonths(start, end)
	if err != nil {
		return nil, err
	}
	byMonth, err := indicesByMonth(expected, indices)
	if err != nil {
		return nil, err
	}
	steps := make([]IndexStep, 0, len(expected))
	for _, m := range expected {
		step, err := applyIndex(principal, steps, m, byMonth[m])
		if err != nil {
			return nil, err
		}
		steps = append(steps, step)
	}

	return steps, nil
}

// applyIndex corrects the running amount (the principal, or the last step's
// result) by one month's rate.
func applyIndex(principal int64, done []IndexStep, m yearMonth, rate Ratio) (IndexStep, error) {
	current := principal
	if len(done) > 0 {
		current = done[len(done)-1].After
	}
	rate, err := CheckMonthlyRate("indices", rate)
	if err != nil {
		return IndexStep{}, err
	}
	after, ok := PortionCents(current, PPM+int64(rate))
	if !ok {
		return IndexStep{}, Error{"indices", "overflow"}
	}

	return IndexStep{m.year, m.month, int64(rate), current, after}, nil
}

// indicesByMonth rejects missing, duplicate and extra months.
func indicesByMonth(expected []yearMonth, indices []MonthlyIndex) (map[yearMonth]Ratio, error) {
	byMonth := make(map[yearMonth]Ratio, len(indices))
	for _, entry := range indices {
		byMonth[yearMonth{entry.Year, entry.Month}] = entry.Rate
	}
	if len(indices) != len(expected) || len(byMonth) != len(expected) {
		return nil, Error{"indices", "index_months"}
	}
	for _, m := range expected {
		if _, ok := byMonth[m]; !ok {
			return nil, Error{"indices", "index_months"}
		}
	}

	return byMonth, nil
}

func finishCorrection(principal int64, start, end time.Time, days int64, steps []IndexStep, rate Ratio, mode InterestMode) (CorrectionResult, error) {
	corrected := principal
	if len(steps) > 0 {
		corrected = steps[len(steps)-1].After
	}
	interest, ok := Interest(corrected, days, rate, mode)
	if !ok {
		return CorrectionResult{}, Error{"interest_rate", "overflow"}
	}
	if corrected > math.MaxInt64-interest {
		return CorrectionResult{}, Error{"principal", "overflow"}
	}

	return CorrectionResult{
		Principal: principal, Start: ISODate(start), End: ISODate(end), Steps: steps, Corrected: corrected,
		Correction: corrected - principal, Days: days, InterestMode: mode, InterestRatePPM: int64(rate),
		Interest: interest, Total: corrected + interest,
	}, nil
}
