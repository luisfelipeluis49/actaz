package crmreports_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/services/crmreports"
)

// Rounding is half up on integer basis points; with no outcome the rate is nil.
func TestConversionRoundsHalfUpAndIsNullWithoutOutcomes(t *testing.T) {
	t.Parallel()

	for _, c := range []struct{ won, lost, want int64 }{{1, 2, 3333}, {2, 1, 6667}, {1, 1, 5000}, {1, 7, 1250}} {
		if got := crmreports.ConversionBp(c.won, c.lost); got == nil || *got != c.want {
			t.Errorf("ConversionBp(%d,%d) = %v, want %d", c.won, c.lost, got, c.want)
		}
	}

	for _, c := range [][2]int64{{0, 0}, {-1, 5}, {5, -1}, {-3, 3}} {
		if crmreports.ConversionBp(c[0], c[1]) != nil {
			t.Fatalf("ConversionBp(%d,%d) must be nil", c[0], c[1])
		}
	}
}
