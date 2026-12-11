package jurimetrics_test

import (
	"testing"
	"time"

	j "github.com/luisfelipeluis49/actaz/support/jurimetrics"
)

func str(s string) *string { return &s }

func civil(year int, month time.Month, day int) time.Time {
	return time.Date(year, month, day, 0, 0, 0, 0, time.UTC)
}

func fact(id int64, outcome, area, court string) j.Fact {
	opened, one, pf := civil(2026, 6, 1), int64(1), "pf"

	return j.Fact{CaseID: id, Area: str(area), Court: str(court), Phase: str("knowledge"), Responsible: &one, ClientKind: &pf,
		Outcome: outcome, OutcomeAt: civil(2026, 6, 10), OpenedOn: &opened}
}

func many(count int, outcome, area, court string, fromID int64) []j.Fact {
	facts := make([]j.Fact, count)
	for i := range facts {
		facts[i] = fact(fromID+int64(i), outcome, area, court)
	}

	return facts
}

func refs(facts []j.Fact) []*j.Fact {
	out := make([]*j.Fact, len(facts))
	for i := range facts {
		out[i] = &facts[i]
	}

	return out
}

func joined(parts ...[]j.Fact) []j.Fact {
	var all []j.Fact
	for _, p := range parts {
		all = append(all, p...)
	}

	return all
}

func TestWilsonMatchesThePublishedValues(t *testing.T) {
	t.Parallel()

	// z = 1.96. 0/10 -> [0, 27.75%], 5/10 -> [23.66%, 76.34%], 10/10 -> [72.25%, 100%].
	cases := []struct{ s, n, low, high int64 }{{0, 10, 0, 2775}, {5, 10, 2366, 7634}, {10, 10, 7225, 10000}, {8, 10, 4902, 9433}}
	for _, tc := range cases {
		if low, high := j.WilsonBP(tc.s, tc.n); low != tc.low || high != tc.high {
			t.Errorf("WilsonBP(%d, %d) = (%d, %d), want (%d, %d)", tc.s, tc.n, low, high, tc.low, tc.high)
		}
	}
}

func TestWilsonStaysInsideTheUnitIntervalAndHandlesEmpty(t *testing.T) {
	t.Parallel()

	if low, high := j.WilsonBP(0, 0); low != 0 || high != 0 {
		t.Errorf("empty = (%d, %d)", low, high)
	}
	if low, _ := j.WilsonBP(-3, 10); low != 0 {
		t.Errorf("negative successes low = %d", low)
	}
	if _, high := j.WilsonBP(30, 10); high != 10000 {
		t.Errorf("excess successes high = %d", high)
	}
}

func TestRatesRoundHalfUpInBasisPoints(t *testing.T) {
	t.Parallel()

	for _, tc := range [][3]int64{{1, 3, 3333}, {2, 3, 6667}, {1, 8, 1250}, {0, 0, 0}} {
		if got := j.RateBP(tc[0], tc[1]); got != tc[2] {
			t.Errorf("RateBP(%d, %d) = %d, want %d", tc[0], tc[1], got, tc[2])
		}
	}
}

func TestSummaryDefinesSuccessOverMeritsAndSettlementOverAll(t *testing.T) {
	t.Parallel()

	facts := joined(many(3, "procedente", "a", "tj", 1), many(1, "parcialmente_procedente", "a", "tj", 10),
		many(2, "improcedente", "a", "tj", 20), many(4, "acordo", "a", "tj", 30))
	s := j.Summarize(refs(facts))

	if s.N != 10 || s.Merits != 6 || s.Successes != 4 || s.Settlements != 4 {
		t.Errorf("counts %+v", s)
	}
	if *s.SuccessBP != 6667 || *s.SettlementBP != 4000 || *s.AverageDays != 9 {
		t.Errorf("rates %d %d %d", *s.SuccessBP, *s.SettlementBP, *s.AverageDays)
	}
}

func TestRatesAreWithheldBelowTheSmallCellFloor(t *testing.T) {
	t.Parallel()

	facts := many(4, "procedente", "a", "tj", 1)
	s := j.Summarize(refs(facts))

	if s.N != 4 || s.SuccessBP != nil || s.SettlementBP != nil || s.AverageDays != nil || s.SuccessLowBP != nil || s.SuccessHighBP != nil {
		t.Errorf("a four-case summary must withhold every rate: %+v", s)
	}
}

func TestGroupsBelowFiveCasesAreDroppedWithoutAPlaceholder(t *testing.T) {
	t.Parallel()

	facts := joined(many(5, "procedente", "direito-do-trabalho", "TRT", 1), many(4, "improcedente", "direito-tributario", "TRF", 100))
	lookup := j.Lookup{AreaTitle: func(slug string) string { return map[string]string{"direito-do-trabalho": "Direito do Trabalho"}[slug] }}
	groups := lookup.Aggregate(facts, "area")

	if len(groups) != 1 || groups[0].Label != "Direito do Trabalho" || groups[0].N != 5 {
		t.Errorf("groups %+v", groups)
	}
}

func TestOverviewReportsNothingWhenTheWholeHistoryIsTiny(t *testing.T) {
	t.Parallel()

	overview := j.Lookup{}.Overview(many(4, "procedente", "a", "tj", 1))

	if overview.Total != nil || len(overview.Distribution) != 0 || len(overview.Dimensions) != len(j.Dimensions) {
		t.Errorf("tiny history leaked %+v", overview)
	}
	for _, table := range overview.Dimensions {
		if len(table.Groups) != 0 {
			t.Errorf("%s has groups", table.Key)
		}
	}
}

func TestDistributionDropsSmallCellsAndKeepsOutcomeOrder(t *testing.T) {
	t.Parallel()

	facts := joined(many(6, "acordo", "a", "tj", 1), many(5, "procedente", "a", "tj", 10), many(2, "outro", "a", "tj", 20))
	rows := j.Distribution(facts)

	if len(rows) != 2 || rows[0] != (j.OutcomeCount{Outcome: "procedente", N: 5}) || rows[1] != (j.OutcomeCount{Outcome: "acordo", N: 6}) {
		t.Errorf("rows %+v", rows)
	}
}

func TestEstimateNeedsTenMeritsCasesAndPrefersAreaAndCourt(t *testing.T) {
	t.Parallel()

	facts := joined(many(6, "procedente", "a", "tj", 1), many(4, "improcedente", "a", "tj", 10), many(10, "improcedente", "a", "outro-tribunal", 30))
	found := j.EstimateFor(facts, 999, str("a"), str("tj"))

	if found == nil || found.Basis != j.BasisAreaCourt || found.Sample != 10 || found.SuccessBP != 6000 || found.LowBP != 3127 || found.HighBP != 8318 {
		t.Errorf("estimate %+v", found)
	}
}

func TestEstimateFallsBackToTheAreaAndNeverReportsAThinSample(t *testing.T) {
	t.Parallel()

	facts := joined(many(9, "procedente", "a", "tj", 1), many(5, "improcedente", "a", "outro-tribunal", 30))
	found := j.EstimateFor(facts, 999, str("a"), str("tj"))

	if found == nil || found.Basis != j.BasisArea || found.Sample != 14 {
		t.Errorf("fallback estimate %+v", found)
	}
	if j.EstimateFor(facts[:9], 999, str("a"), str("tj")) != nil || j.EstimateFor(facts, 999, str("outra-area"), str("tj")) != nil ||
		j.EstimateFor(facts, 999, nil, str("tj")) != nil {
		t.Error("a thin or missing sample must yield no estimate")
	}
}

func TestEstimateExcludesTheSelectedCaseItself(t *testing.T) {
	t.Parallel()

	facts := many(10, "procedente", "a", "tj", 1)

	if j.EstimateFor(facts, 3, str("a"), str("tj")) != nil || j.EstimateFor(facts, 99, str("a"), str("tj")) == nil {
		t.Error("excluding a case must drop the sample below the floor")
	}
}

func TestFilterAppliesPeriodAndResponsible(t *testing.T) {
	t.Parallel()

	facts, other, one := many(3, "procedente", "a", "tj", 1), int64(2), int64(1)
	facts[0].Responsible = &other
	facts[1].OutcomeAt = civil(2025, 1, 1)
	kept := j.Filter(facts, civil(2026, 6, 1), civil(2026, 7, 1), &one)

	if len(kept) != 1 || kept[0].CaseID != 3 {
		t.Errorf("kept %+v", kept)
	}
}
