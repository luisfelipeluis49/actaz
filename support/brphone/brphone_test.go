package brphone_test

import (
	"fmt"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/brphone"
)

func TestNormalizesDomesticAndInternationalNumbers(t *testing.T) {
	t.Parallel()

	for _, input := range []string{"(55) 3234-5678", "55 55 3234-5678", "+55 (55) 3234-5678"} {
		if got := brphone.Normalize(input); got != "+555532345678" {
			t.Fatalf("%q = %q", input, got)
		}
	}

	if got := brphone.Normalize("11999876543"); got != "+5511999876543" {
		t.Fatalf("mobile = %q", got)
	}

	for _, invalid := range []string{"+1 415 555 0123", "+55 11 0000-0000", "11 89987-6543", "11999876543 x1"} {
		if got := brphone.Normalize(invalid); got != "" {
			t.Fatalf("%q = %q, want invalid", invalid, got)
		}
	}
}

func TestOnlyTheGeographicAreaCodesAreAccepted(t *testing.T) {
	t.Parallel()

	accepted := 0
	for ddd := 0; ddd <= 99; ddd++ {
		if brphone.Normalize(fmt.Sprintf("%02d99987-6543", ddd)) != "" {
			accepted++
		}
	}

	if accepted != 67 {
		t.Fatalf("accepted %d area codes, want 67", accepted)
	}
}
