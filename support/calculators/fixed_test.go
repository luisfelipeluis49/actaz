package calculators_test

import (
	"testing"

	c "github.com/luisfelipeluis49/actaz/support/calculators"
)

func TestParsesPtBrPercentagesIntoPpm(t *testing.T) {
	t.Parallel()

	for text, want := range map[string]c.Ratio{"1,5": 15_000, "1%": 10_000, "0,0001": 1, "100": 1_000_000, "2,5": 25_000} {
		if got, ok := c.ParsePercent(text); !ok || got != want {
			t.Errorf("%q: got %d %v, want %d", text, got, ok, want)
		}
	}
}

func TestRejectsMalformedPercentages(t *testing.T) {
	t.Parallel()

	for _, bad := range []string{"", "-1", "1.5", "1,00001", "1,2,3", "abc", ",5", "+1"} {
		if _, ok := c.ParsePercent(bad); ok {
			t.Errorf("%q must be rejected", bad)
		}
	}
}

func TestRoundsExactHalfUpAndBelow(t *testing.T) {
	t.Parallel()

	cases := []struct {
		n, d, want int64
		ok         bool
	}{{1, 2, 1, true}, {3, 2, 2, true}, {1, 3, 0, true}, {2, 3, 1, true}, {-1, 2, 0, false}, {1, 0, 0, false}}
	for _, tc := range cases {
		if got, ok := c.DivRound(tc.n, tc.d); got != tc.want || ok != tc.ok {
			t.Errorf("DivRound(%d,%d) = %d,%v want %d,%v", tc.n, tc.d, got, ok, tc.want, tc.ok)
		}
	}
}

func TestPortionOfCentsRoundsHalfUp(t *testing.T) {
	t.Parallel()

	// 50 cents at 1% is 0.5 cent, which rounds to 1; 49 cents is 0.49, which rounds to 0.
	if got, _ := c.PortionCents(50, 10_000); got != 1 {
		t.Errorf("50c at 1%% = %d, want 1", got)
	}
	if got, _ := c.PortionCents(49, 10_000); got != 0 {
		t.Errorf("49c at 1%% = %d, want 0", got)
	}
}

func TestGrowthFactorIsExactForSimplePowers(t *testing.T) {
	t.Parallel()

	got, ok := c.GrowthFactor(10_000, 2)
	if !ok || got.Int64() != 1_020_100_000_000 {
		t.Errorf("1%% for two months = %v %v, want 1.0201", got, ok)
	}
	if got, _ := c.GrowthFactor(10_000, 0); got.Int64() != c.FactorScale {
		t.Errorf("exponent zero = %v, want the scale", got)
	}
}

func TestGrowthFactorReportsOverflowInsteadOfWrapping(t *testing.T) {
	t.Parallel()

	if _, ok := c.GrowthFactor(1_000_000, 360); ok {
		t.Error("100% for 360 months must overflow")
	}
}
