// Package jurimetrics computes statistics over the firm's own case history
// (#71, ADR 0071). Historical statistics only: no model, no LLM, no legal
// advice. Every fact comes from cases the viewer may see, so a sealed or
// confidential case the viewer cannot see changes no count. Groups smaller than
// MinCell are dropped, and nothing here carries a case title, a client name or
// any sealed text: only counts, enum keys, basis points and member names.
//
// Definitions (see the ADR): outcomes are recorded from the firm's client's
// side.
//   - Êxito: procedente or parcialmente_procedente, over the cases decided on
//     the merits (those two plus improcedente).
//   - Acordo: acordo over every case with a recorded outcome.
//   - Duração: whole days from opened_on to outcome_at, over cases with both.
package jurimetrics

import (
	"math"
	"slices"
	"time"
)

// MinCell is the size below which a group is never shown (min-cell suppression).
const MinCell int64 = 5

// MinSample is how many similar cases decided on the merits an estimate needs.
const MinSample int64 = 10

// z95 is z for a 95% two-sided interval.
const z95 = 1.96

const (
	basisPoints = 10_000
	oneDay      = 24 * time.Hour
)

// Outcomes of a case, from the firm's client's side, in display order.
var Outcomes = []string{
	"procedente", "parcialmente_procedente", "improcedente", "acordo", "desistencia", "extinto_sem_merito", "outro",
}

// Fact is one closed case with an outcome. It holds no title, no client name
// and no free text.
type Fact struct {
	CaseID      int64
	Area        *string
	Court       *string
	District    *string
	Phase       *string
	Responsible *int64
	ClientKind  *string // "pf" or "pj", from the linked contact
	Outcome     string
	OutcomeAt   time.Time
	OpenedOn    *time.Time
}

func (f Fact) isSuccess() bool {
	return f.Outcome == "procedente" || f.Outcome == "parcialmente_procedente"
}

func (f Fact) isMerits() bool { return f.isSuccess() || f.Outcome == "improcedente" }

// durationDays is the whole days from opening to outcome; false without an
// opening date or when the dates are out of order.
func (f Fact) durationDays() (int64, bool) {
	if f.OpenedOn == nil {
		return 0, false
	}
	days := int64(f.OutcomeAt.Sub(*f.OpenedOn) / oneDay)

	return days, days >= 0
}

// Summary aggregates a set of facts. Rates below the small-cell floor are nil.
type Summary struct {
	N           int64  `json:"n"`
	Merits      int64  `json:"merits"`
	Successes   int64  `json:"successes"`
	Settlements int64  `json:"settlements"`
	SuccessBP   *int64 `json:"success_bp"`
	// SuccessLowBP and SuccessHighBP are the Wilson 95% interval, in basis points.
	SuccessLowBP  *int64 `json:"success_low_bp"`
	SuccessHighBP *int64 `json:"success_high_bp"`
	// SettlementBP is settlements over every case with an outcome.
	SettlementBP *int64 `json:"settlement_bp"`
	// AverageDays is nil below MinCell cases with both dates.
	AverageDays *int64 `json:"average_days"`
}

func ptr(v int64) *int64 { return &v }

func countIf(facts []*Fact, keep func(*Fact) bool) int64 {
	n := int64(0)
	for _, f := range facts {
		if keep(f) {
			n++
		}
	}

	return n
}

// Summarize summarises facts.
func Summarize(facts []*Fact) Summary {
	s := Summary{
		N:           int64(len(facts)),
		Merits:      countIf(facts, func(f *Fact) bool { return f.isMerits() }),
		Successes:   countIf(facts, func(f *Fact) bool { return f.isSuccess() }),
		Settlements: countIf(facts, func(f *Fact) bool { return f.Outcome == "acordo" }),
	}
	if s.Merits >= MinCell {
		low, high := WilsonBP(s.Successes, s.Merits)
		s.SuccessBP, s.SuccessLowBP, s.SuccessHighBP = ptr(RateBP(s.Successes, s.Merits)), ptr(low), ptr(high)
	}
	if s.N >= MinCell {
		s.SettlementBP = ptr(RateBP(s.Settlements, s.N))
	}
	s.AverageDays = averageDays(facts)

	return s
}

func averageDays(facts []*Fact) *int64 {
	total, n := int64(0), int64(0)
	for _, f := range facts {
		if days, ok := f.durationDays(); ok {
			total, n = total+days, n+1
		}
	}
	if n < MinCell {
		return nil
	}

	return ptr(total / n)
}

// RateBP is numerator / denominator in basis points, rounded half up; zero when
// the denominator is not positive.
func RateBP(numerator, denominator int64) int64 {
	if denominator <= 0 {
		return 0
	}

	return (numerator*2*basisPoints + denominator) / (2 * denominator)
}

// WilsonBP is the Wilson score interval (z = 1.96) for successes out of n, in
// basis points: (low, high). It is (0, 0) for n <= 0. Statistics only, so
// float64 is fine here; money never goes through it.
func WilsonBP(successes, n int64) (int64, int64) {
	if n <= 0 {
		return 0, 0
	}
	nf := float64(n)
	p := float64(min(max(successes, 0), n)) / nf
	z2 := z95 * z95
	denominator := 1.0 + z2/nf
	centre := (p + z2/(2.0*nf)) / denominator
	margin := z95 * math.Sqrt(p*(1.0-p)/nf+z2/(4.0*nf*nf)) / denominator

	return toBP(centre - margin), toBP(centre + margin)
}

func toBP(value float64) int64 {
	return int64(math.Round(math.Min(math.Max(value, 0), 1) * basisPoints))
}

// Estimate is the empirical rate among similar closed cases. It is never
// produced below MinSample.
type Estimate struct {
	Basis string `json:"basis"` // "area_court", or "area" (the fallback)
	// Sample is the similar cases decided on the merits: the sample behind the
	// rate and the interval.
	Sample    int64 `json:"sample"`
	SuccessBP int64 `json:"success_bp"`
	LowBP     int64 `json:"low_bp"`
	HighBP    int64 `json:"high_bp"`
	// SettlementBP is over every similar case with an outcome (Similar).
	SettlementBP int64 `json:"settlement_bp"`
	Similar      int64 `json:"similar"`
}

// Basis values of an Estimate.
const (
	BasisAreaCourt = "area_court"
	BasisArea      = "area"
)

// EstimateFor is the rate among similar closed cases for an open case in area
// at court: same area and court, falling back to the area alone. nil means
// "amostra insuficiente": the page shows no number, no sample size and no
// interval, so a thin sample is never read as a prediction. excludeCaseID keeps
// the case itself out.
func EstimateFor(facts []Fact, excludeCaseID int64, area, court *string) *Estimate {
	if area == nil {
		return nil
	}
	var sameArea []*Fact
	for i := range facts {
		if facts[i].CaseID != excludeCaseID && equal(facts[i].Area, area) {
			sameArea = append(sameArea, &facts[i])
		}
	}
	if court != nil {
		narrow := slices.DeleteFunc(slices.Clone(sameArea), func(f *Fact) bool { return !equal(f.Court, court) })
		if found := buildEstimate(narrow, BasisAreaCourt); found != nil {
			return found
		}
	}

	return buildEstimate(sameArea, BasisArea)
}

func equal(a, b *string) bool { return a != nil && b != nil && *a == *b }

func buildEstimate(similar []*Fact, basis string) *Estimate {
	s := Summarize(similar)
	if s.Merits < MinSample {
		return nil
	}
	low, high := WilsonBP(s.Successes, s.Merits)

	return &Estimate{
		Basis: basis, Sample: s.Merits, SuccessBP: RateBP(s.Successes, s.Merits), LowBP: low, HighBP: high,
		SettlementBP: RateBP(s.Settlements, s.N), Similar: s.N,
	}
}

// Filter keeps facts whose outcome date is in [from, until) and, if given,
// whose responsible member matches.
func Filter(facts []Fact, from, until time.Time, responsible *int64) []Fact {
	return slices.DeleteFunc(slices.Clone(facts), func(f Fact) bool {
		outside := f.OutcomeAt.Before(from) || !f.OutcomeAt.Before(until)

		return outside || (responsible != nil && (f.Responsible == nil || *f.Responsible != *responsible))
	})
}
