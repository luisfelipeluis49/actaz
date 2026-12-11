package calculators_test

import (
	"testing"
	"time"

	c "github.com/luisfelipeluis49/actaz/support/calculators"
)

const onePercent c.Ratio = 10_000

func day(text string) time.Time {
	d, err := time.Parse(time.DateOnly, text)
	if err != nil {
		panic(err)
	}

	return d
}

func wantInterest(t *testing.T, principal, days int64, rate c.Ratio, mode c.InterestMode, want int64) {
	t.Helper()

	if got, ok := c.Interest(principal, days, rate, mode); !ok || got != want {
		t.Errorf("Interest(%d, %d, %d, %s) = %d,%v want %d", principal, days, rate, mode, got, ok, want)
	}
}

func TestSimpleInterestIsProRataOnAThirtyDayMonth(t *testing.T) {
	t.Parallel()

	wantInterest(t, 1_000_000, 30, onePercent, c.Simple, 10_000)
	wantInterest(t, 1_000_000, 15, onePercent, c.Simple, 5_000)
}

func TestCompoundInterestCompoundsWholeMonthsAndProRatesTheRest(t *testing.T) {
	t.Parallel()

	// Sixty days is two commercial months: 1,01 × 1,01 = 1,0201, so R$ 201,00 on R$ 10.000,00.
	wantInterest(t, 1_000_000, 60, onePercent, c.Compound, 20_100)
	wantInterest(t, 1_000_000, 30, onePercent, c.Compound, 10_000)
}

func TestInterestRoundsAnExactHalfCentUp(t *testing.T) {
	t.Parallel()

	wantInterest(t, 50, 30, onePercent, c.Simple, 1)
	wantInterest(t, 49, 30, onePercent, c.Simple, 0)
}

func TestZeroRateAndZeroDaysProduceNoInterest(t *testing.T) {
	t.Parallel()

	wantInterest(t, 1_000_000, 90, 0, c.Compound, 0)
	wantInterest(t, 1_000_000, 0, onePercent, c.Simple, 0)
	if _, ok := c.Interest(1_000_000, -1, onePercent, c.Simple); ok {
		t.Error("negative days must be refused")
	}
}

func TestCompoundPowerOverflowIsReportedNotWrapped(t *testing.T) {
	t.Parallel()

	if _, ok := c.Interest(1_000_000, 360*30, 1_000_000, c.Compound); ok {
		t.Error("overflowing compound interest must be reported")
	}
}

func idx(year, month int, ppm int64) c.MonthlyIndex {
	return c.MonthlyIndex{Year: year, Month: month, Rate: c.Ratio(ppm)}
}

func TestCorrectionWorkedExampleMatchesTheHandComputation(t *testing.T) {
	t.Parallel()

	// R$ 10.000,00 from 15/01/2026 to 15/03/2026; indices apply to Feb and Mar (the start month is excluded).
	// 1.000.000 × 1,01 = 1.010.000; × 1,01 = 1.020.100. Simple 1% over 59 days on 1.020.100:
	// 10.201 × 59 / 30 = 20.061,97, which rounds to 20.062.
	got, err := c.CorrectDebt(1_000_000, day("2026-01-15"), day("2026-03-15"),
		[]c.MonthlyIndex{idx(2026, 2, 10_000), idx(2026, 3, 10_000)}, onePercent, c.Simple)
	if err != nil {
		t.Fatal(err)
	}
	if got.Days != 59 || len(got.Steps) != 2 || got.Steps[0].After != 1_010_000 || got.Corrected != 1_020_100 ||
		got.Correction != 20_100 || got.Interest != 20_062 || got.Total != 1_040_162 {
		t.Errorf("unexpected correction %+v", got)
	}
}

func TestAStartAndEndInTheSameMonthNeedNoIndex(t *testing.T) {
	t.Parallel()

	got, err := c.CorrectDebt(250_000, day("2026-05-01"), day("2026-05-31"), nil, 0, c.Simple)
	if err != nil || got.Corrected != 250_000 || got.Total != 250_000 {
		t.Errorf("got %+v, %v", got, err)
	}
}

func wantError(t *testing.T, err error, field, reason string) {
	t.Helper()

	got, ok := err.(c.Error)
	if !ok || got.Field != field || got.Reason != reason {
		t.Errorf("error = %v, want %s/%s", err, field, reason)
	}
}

func TestCorrectionRejectsMissingDuplicateAndExtraIndexMonths(t *testing.T) {
	t.Parallel()

	start, end := day("2026-01-15"), day("2026-03-15")
	missing := []c.MonthlyIndex{idx(2026, 2, 10_000)}
	duplicate := []c.MonthlyIndex{idx(2026, 2, 10_000), idx(2026, 2, 10_000), idx(2026, 3, 10_000)}
	extra := []c.MonthlyIndex{idx(2026, 1, 10_000), idx(2026, 2, 10_000), idx(2026, 3, 10_000)}
	for _, indices := range [][]c.MonthlyIndex{missing, duplicate, extra} {
		_, err := c.CorrectDebt(1_000_000, start, end, indices, onePercent, c.Simple)
		wantError(t, err, "indices", "index_months")
	}
}

func TestCorrectionRejectsNegativeAbsurdAndBackwardsInputs(t *testing.T) {
	t.Parallel()

	start, end := day("2026-01-15"), day("2026-02-15")
	indices := []c.MonthlyIndex{idx(2026, 2, 10_000)}
	_, err := c.CorrectDebt(0, start, end, indices, onePercent, c.Simple)
	wantError(t, err, "principal", "amount")
	_, err = c.CorrectDebt(10_000_000_001, start, end, indices, onePercent, c.Simple)
	wantError(t, err, "principal", "amount")
	_, err = c.CorrectDebt(1_000, start, end, []c.MonthlyIndex{idx(2026, 2, -1)}, onePercent, c.Simple)
	wantError(t, err, "indices", "rate")
	_, err = c.CorrectDebt(1_000, end, start, nil, onePercent, c.Simple)
	wantError(t, err, "end", "order")
	_, err = c.CorrectDebt(1_000, start, end, indices, 1_000_000, c.Simple)
	wantError(t, err, "interest_rate", "rate")
}

func TestPercentageFeeIsBaseTimesPercentRoundedToCents(t *testing.T) {
	t.Parallel()

	if got, err := c.PercentageFee(1_000_000, 200_000); err != nil || got != 200_000 {
		t.Errorf("20%% of R$ 10.000,00 = %d, %v", got, err)
	}
	if got, err := c.PercentageFee(50, onePercent); err != nil || got != 1 {
		t.Errorf("0,5 centavo must round up, got %d, %v", got, err)
	}
}

func TestPercentageFeeRejectsZeroAndAboveOneHundredPercent(t *testing.T) {
	t.Parallel()

	_, err := c.PercentageFee(1_000, 0)
	wantError(t, err, "percent", "rate")
	_, err = c.PercentageFee(1_000, 1_000_001)
	wantError(t, err, "percent", "rate")
}

func TestPriceMatchesTheTextbookInstalment(t *testing.T) {
	t.Parallel()

	// R$ 10.000,00 at 1% over 12 months: PMT = 888,4879 → R$ 888,49.
	plan, err := c.BuildInstallmentPlan(1_000_000, 12, onePercent, c.Price)
	if err != nil {
		t.Fatal(err)
	}
	first := plan.Rows[0]
	if first.Instalment != 88_849 || first.Interest != 10_000 || first.Amortization != 78_849 || first.Balance != 921_151 {
		t.Errorf("first row %+v", first)
	}
}

func TestSACMatchesTheHandSchedule(t *testing.T) {
	t.Parallel()

	// R$ 12.000,00 at 1% over 12 months: amortization R$ 1.000,00 a month, interest on the balance.
	plan, err := c.BuildInstallmentPlan(1_200_000, 12, onePercent, c.SAC)
	if err != nil {
		t.Fatal(err)
	}
	first, last := plan.Rows[0], plan.Rows[11]
	if first.Amortization != 100_000 || first.Interest != 12_000 || first.Instalment != 112_000 ||
		last.Interest != 1_000 || last.Instalment != 101_000 || plan.TotalInterest != 78_000 {
		t.Errorf("unexpected SAC schedule %+v", plan)
	}
}

func TestPriceRoundsAHalfCentInstalmentUp(t *testing.T) {
	t.Parallel()

	plan, err := c.BuildInstallmentPlan(50, 1, onePercent, c.Price)
	row := plan.Rows[0]
	if err != nil || row.Instalment != 51 || row.Interest != 1 || row.Balance != 0 {
		t.Errorf("row %+v, %v", row, err)
	}
}

func TestInstalmentPlansKeepTheInvariantsForBothSystems(t *testing.T) {
	t.Parallel()

	cases := []struct {
		principal int64
		months    uint32
		ppm       int64
	}{{1_000_000, 12, 10_000}, {123_457, 7, 2_345}, {99_999_999, 360, 500}, {1, 1, 100_000}, {2_500_075, 36, 0}}
	for _, tc := range cases {
		for _, system := range []c.AmortizationSystem{c.Price, c.SAC} {
			plan, err := c.BuildInstallmentPlan(tc.principal, tc.months, c.Ratio(tc.ppm), system)
			if err != nil {
				t.Fatal(err)
			}
			wantPlanInvariants(t, plan, tc.principal, int(tc.months))
		}
	}
}

func wantPlanInvariants(t *testing.T, plan c.InstallmentPlan, principal int64, months int) {
	t.Helper()

	var amortized, paid, interest int64
	for _, row := range plan.Rows {
		amortized += row.Amortization
		paid += row.Instalment
		interest += row.Interest
		if row.Instalment < 0 || row.Amortization < 0 {
			t.Errorf("negative row %+v", row)
		}
	}
	if amortized != principal || plan.Rows[len(plan.Rows)-1].Balance != 0 || len(plan.Rows) != months ||
		paid != plan.TotalPaid || interest != plan.TotalInterest || paid-principal != interest {
		t.Errorf("invariants broken for %s: %+v", plan.System, plan)
	}
}

func TestPriceInstalmentsAreConstantExceptTheLastResidual(t *testing.T) {
	t.Parallel()

	plan, err := c.BuildInstallmentPlan(1_000_000, 12, onePercent, c.Price)
	if err != nil {
		t.Fatal(err)
	}
	first := plan.Rows[0].Instalment
	for _, row := range plan.Rows[:11] {
		if row.Instalment != first {
			t.Errorf("instalment %d differs from %d", row.Instalment, first)
		}
	}
	if d := plan.Rows[11].Instalment - first; d > 12 || d < -12 {
		t.Errorf("the residual is %d cents", d)
	}
}

func TestInstallmentRejectionsCoverMonthsRatesAndOverflow(t *testing.T) {
	t.Parallel()

	_, err := c.BuildInstallmentPlan(1_000, 0, onePercent, c.Price)
	wantError(t, err, "months", "months")
	_, err = c.BuildInstallmentPlan(1_000, 361, onePercent, c.SAC)
	wantError(t, err, "months", "months")
	_, err = c.BuildInstallmentPlan(1_000, 12, 100_001, c.Price)
	wantError(t, err, "rate", "rate")
	_, err = c.BuildInstallmentPlan(1_000_000, 360, 100_000, c.Price)
	wantError(t, err, "principal", "overflow")
}

func TestNoticeGrowsThreeDaysPerFullYearAfterTheFirstUpToNinety(t *testing.T) {
	t.Parallel()

	for years, want := range map[int64]int64{0: 30, 1: 30, 2: 33, 6: 45, 21: 90, 40: 90} {
		if got := c.NoticeDays(years); got != want {
			t.Errorf("NoticeDays(%d) = %d, want %d", years, got, want)
		}
	}
}

func TestTheFifteenDayFractionRuleDecidesWhetherAMonthCounts(t *testing.T) {
	t.Parallel()

	cases := []struct {
		from, to string
		want     int64
	}{{"2026-01-16", "2026-01-30", 1}, {"2026-01-17", "2026-01-30", 0}, {"2026-01-01", "2026-12-31", 12}, {"2026-03-01", "2026-02-01", 0}}
	for _, tc := range cases {
		if got := c.MonthsCounted(day(tc.from), day(tc.to)); got != tc.want {
			t.Errorf("MonthsCounted(%s, %s) = %d, want %d", tc.from, tc.to, got, tc.want)
		}
	}
}

func TestSeveranceWorkedExampleMatchesTheHandComputation(t *testing.T) {
	t.Parallel()

	// Salary R$ 3.000,00, admitted 10/03/2020, dismissed 20/12/2026, FGTS R$ 20.000,00. Six full years: notice 45
	// days, projected end 03/02/2027. Saldo 20/30 = 2.000,00; aviso 4.500,00; 13º 13 avos = 3.250,00; vacation
	// 10/03/2026..03/02/2027 = 11 months = 2.750,00 plus 1/3 = 916,67; FGTS fine 40% = 8.000,00.
	got, err := c.Severance(c.SeveranceInput{Salary: 300_000, Admission: day("2020-03-10"), Dismissal: day("2026-12-20"), FGTSBalance: 2_000_000})
	if err != nil {
		t.Fatal(err)
	}
	if got.FullYears != 6 || got.NoticeDays != 45 || got.ProjectedEnd != "2027-02-03" || got.ThirteenthMonths != 13 ||
		got.VacationMonths != 11 || got.VacationPeriodStart != "2026-03-10" || got.Total != 2_141_667 {
		t.Errorf("unexpected severance %+v", got)
	}
	wantSeveranceItems(t, got.Items)
}

func wantSeveranceItems(t *testing.T, items []c.SeveranceItem) {
	t.Helper()

	want := []c.SeveranceItem{{"saldo_salario", 20, "days", 200_000}, {"aviso_previo", 45, "days", 450_000},
		{"decimo_terceiro", 13, "months", 325_000}, {"ferias_proporcionais", 11, "months", 275_000},
		{"terco_ferias", 11, "months", 91_667}, {"multa_fgts", 40, "percent", 800_000}}
	if len(items) != len(want) {
		t.Fatalf("got %d items, want %d", len(items), len(want))
	}
	for i := range want {
		if items[i] != want[i] {
			t.Errorf("item %d = %+v, want %+v", i, items[i], want[i])
		}
	}
}

func TestADismissalInsideTheFirstYearUsesThirtyDaysAndTheFractionRule(t *testing.T) {
	t.Parallel()

	got, err := c.Severance(c.SeveranceInput{Salary: 300_000, Admission: day("2025-06-01"), Dismissal: day("2025-06-10")})
	if err != nil {
		t.Fatal(err)
	}
	if got.FullYears != 0 || got.NoticeDays != 30 || got.ProjectedEnd != "2025-07-10" || got.ThirteenthMonths != 1 ||
		got.VacationMonths != 1 || got.Total != 100_000+300_000+25_000+25_000+8_333 {
		t.Errorf("unexpected severance %+v", got)
	}
}

func TestSeveranceRejectsZeroSalaryReversedDatesAndAbsurdService(t *testing.T) {
	t.Parallel()

	base := c.SeveranceInput{Salary: 300_000, Admission: day("2020-01-01"), Dismissal: day("2020-06-01")}
	cases := []struct {
		change        func(*c.SeveranceInput)
		field, reason string
	}{
		{func(in *c.SeveranceInput) { in.Salary = 0 }, "salary", "amount"},
		{func(in *c.SeveranceInput) { in.Admission = day("2021-01-01") }, "dismissal", "order"},
		{func(in *c.SeveranceInput) { in.Admission = day("1900-01-01") }, "dismissal", "period"},
		{func(in *c.SeveranceInput) { in.FGTSBalance = -1 }, "fgts_balance", "amount"},
	}
	for _, tc := range cases {
		in := base
		tc.change(&in)
		_, err := c.Severance(in)
		wantError(t, err, tc.field, tc.reason)
	}
}
