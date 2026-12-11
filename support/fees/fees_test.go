package fees_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/fees"
)

func ptr[T any](v T) *T { return &v }

func success(bps, sucumbencia int64) fees.Input {
	return fees.Input{
		Mode:             ptr(fees.Exito),
		PercentageBps:    ptr(bps),
		BenefitCents:     ptr(int64(10_000_000)),
		SucumbenciaCents: ptr(sucumbencia),
		SuccessInMoney:   ptr(true),
	}
}

// CED art. 49 (moderation above 30%) and art. 50 (50% ceiling), with the
// examples Gemini gave on issue #81 and both inclusive boundaries.
func TestCedArts4950GeminiExamplesAndInclusiveBoundaries(t *testing.T) {
	t.Parallel()

	for _, c := range moderationCases {
		result := fees.Assess(success(c.bps, c.sucumbencia), "civel", nil)
		if *result.ContractualCents != c.total {
			t.Fatalf("contractual = %d, want %d", *result.ContractualCents, c.total)
		}

		if result.Has("success_moderation") != c.warn || result.Blocked() != c.block {
			t.Fatalf("bps %d: warn=%v block=%v", c.bps, result.Has("success_moderation"), result.Blocked())
		}
	}
}

var moderationCases = []struct {
	bps, sucumbencia, total int64
	warn, block             bool
}{
	{3000, 1_000_000, 3_000_000, false, false},
	{4500, 2_000_000, 4_500_000, true, true},
	{3000, 2_000_000, 3_000_000, false, false},
	{3001, 1_999_000, 3_001_000, true, false},
	{3000, 2_000_001, 3_000_000, false, true},
}

// EOAB art. 22: the six modes, a half cent rounds up.
func TestEoabArt22CalculatesAllSixModesAndRoundsHalfACentUp(t *testing.T) {
	t.Parallel()

	for mode, want := range map[fees.Mode]int64{
		fees.Fixo: 123, fees.PercentualSobreValorCausa: 51, fees.Exito: 100,
		fees.PorHora: 369, fees.MensalPartido: 369, fees.Hibrido: 223,
	} {
		input := success(5000, 0)
		input.Mode = ptr(mode)
		input.FixedCents = ptr(int64(123))
		input.ClaimCents = ptr(int64(101))
		input.Units = ptr(int64(3))
		input.BenefitCents = ptr(int64(200))

		if got := *fees.Assess(input, "civel", nil).ContractualCents; got != want {
			t.Fatalf("%s = %d, want %d", mode, got, want)
		}
	}
}

// CED arts. 30 and 48 to 50: the minimum, the practice-area moderation, pure
// success ethics, payment in money and pro bono.
func TestCedArts30484950MoneyMinimumAndPracticeFindings(t *testing.T) {
	t.Parallel()

	assertAreaFindings(t)
	assertPracticeBands(t)
	assertCivilMinimumAndMoney(t, success(3000, 0))
	assertProBono(t)
}

func assertAreaFindings(t *testing.T) {
	t.Helper()

	input := success(3000, 0)
	for area, code := range map[models.PracticeArea]string{
		models.AreaTrabalhista: "practice_moderation", models.AreaPrevidenciario: "practice_moderation",
		models.AreaCriminal: "pure_success_ethics", models.AreaFamilia: "pure_success_ethics",
	} {
		input.FamilyWithoutEconomicGain = area == models.AreaFamilia
		result := fees.Assess(input, area, ptr(int64(3_000_001)))
		if !result.Has(code) || !result.Has("below_minimum") {
			t.Fatalf("%s: findings %+v", area, result.Findings)
		}
	}
}

func assertPracticeBands(t *testing.T) {
	t.Helper()

	for _, area := range []models.PracticeArea{models.AreaTrabalhista, models.AreaPrevidenciario} {
		for _, mode := range []fees.Mode{fees.Exito, fees.Hibrido} {
			for bps, warns := range map[int64]bool{1000: false, 2000: false, 2001: true} {
				fee := success(bps, 0)
				fee.Mode = ptr(mode)
				fee.FixedCents = ptr(int64(100_000))

				if fees.Assess(fee, area, nil).Has("practice_moderation") != warns {
					t.Fatalf("%s %s at %d bp", area, mode, bps)
				}
			}
		}
	}
}

func assertCivilMinimumAndMoney(t *testing.T, input fees.Input) {
	t.Helper()

	if got := fees.Assess(input, "civel", ptr(int64(3_000_000))).Findings; len(got) != 0 {
		t.Fatalf("expected no findings, got %+v", got)
	}

	input.SuccessInMoney = ptr(false)
	if !fees.Assess(input, "civel", nil).Has("success_in_money") {
		t.Fatal("success not in money must warn")
	}
}

func assertProBono(t *testing.T) {
	t.Helper()

	free := fees.Input{Mode: ptr(fees.Fixo), FixedCents: ptr(int64(0)), ProBono: true}
	if !fees.Assess(free, "civel", ptr(int64(100))).Has("pro_bono") {
		t.Fatal("free pro bono must warn")
	}

	free.FixedCents = ptr(int64(1))
	if !fees.Assess(free, "civel", nil).Blocked() {
		t.Fatal("paid pro bono must block")
	}
}

// CED art. 50 uses the rounded fee: 50% of a 101 cent benefit rounds to 51,
// which is above the exact half of an odd benefit.
func TestCedArt50UsesTheRoundedFeeAndExactHalfOfAnOddBenefit(t *testing.T) {
	t.Parallel()

	input := success(5000, 0)
	input.BenefitCents = ptr(int64(101))
	result := fees.Assess(input, "civel", nil)

	if *result.ContractualCents != 51 || !result.Has("quota_litis_limit") {
		t.Fatalf("got %+v", result)
	}
}
