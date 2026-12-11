package brphone_test

import (
	"fmt"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/brphone"
)

func TestNormalizesDomesticAndInternationalNumbers(t *testing.T) {
	t.Parallel()

	for _, input := range []string{"(55) 3234-5678", "55 55 3234-5678", "+55 (55) 3234-5678"} {
		if got, ok := brphone.Normalize(input); !ok || got != "+555532345678" {
			t.Errorf("%q = %q %v", input, got, ok)
		}
	}

	if got, _ := brphone.Normalize("11999876543"); got != "+5511999876543" {
		t.Errorf("mobile = %q", got)
	}

	for _, bad := range []string{"+1 415 555 0123", "+55 11 0000-0000", "11 89987-6543", "11999876543 x1"} {
		if _, ok := brphone.Normalize(bad); ok {
			t.Errorf("%q must be refused", bad)
		}
	}
}

func TestAcceptsTheGeographicDDDsAndRejectsUnassignedCodes(t *testing.T) {
	t.Parallel()

	accepted := 0
	for ddd := 0; ddd <= 99; ddd++ {
		if _, ok := brphone.Normalize(fmt.Sprintf("%02d99987-6543", ddd)); ok {
			accepted++
		}
	}

	if accepted != 67 {
		t.Fatalf("accepted %d DDDs, want 67", accepted)
	}
}
