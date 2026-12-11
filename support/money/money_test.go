package money_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/support/money"
)

func TestParsesPtBrAmountsIntoCents(t *testing.T) {
	t.Parallel()

	for text, want := range map[string]int64{"1.234,56": 123_456, "R$ 1.234,56": 123_456, "1234,5": 123_450, "1.000": 100_000, "0,99": 99, "1.000.000,00": 100_000_000} {
		if got, ok := money.ParseBRL(text); !ok || got != want {
			t.Errorf("%q: got %d %v, want %d", text, got, ok, want)
		}
	}
}

func TestRejectsAmbiguousOrInvalidAmounts(t *testing.T) {
	t.Parallel()

	for _, in := range []string{"", "abc", "-10,00", "1234.56", "1,234", "1.23,00", "12,345", ",50", "1.2345"} {
		if _, ok := money.ParseBRL(in); ok {
			t.Errorf("%q must be rejected", in)
		}
	}
}

func TestFormatsCentsRoundTrip(t *testing.T) {
	t.Parallel()

	text := money.FormatBRL(123_456)
	if text != "R$ 1.234,56" {
		t.Fatalf("got %q", text)
	}
	if got, ok := money.ParseBRL(text); !ok || got != 123_456 {
		t.Errorf("round trip gave %d %v", got, ok)
	}
}
