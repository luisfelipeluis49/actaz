package retention_test

import (
	"testing"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/services/retention"
)

func day(t *testing.T, s string) date.Date {
	t.Helper()

	d, err := date.Parse(s)
	if err != nil {
		t.Fatal(err)
	}

	return d
}

func TestFiveYearsIsCivilArithmetic(t *testing.T) {
	t.Parallel()

	ends := map[string]string{"2021-12-03": "2026-12-03", "2024-02-29": "2029-03-01"}
	for anchor, want := range ends {
		if got := retention.EndsOn(day(t, anchor)); got != day(t, want) {
			t.Fatalf("EndsOn(%s) = %s, want %s", anchor, got, want)
		}
	}

	cutoffs := map[string]string{"2029-02-28": "2024-02-28", "2029-03-01": "2024-02-29"}
	for today, want := range cutoffs {
		if got := retention.Cutoff(day(t, today)); got != day(t, want) {
			t.Fatalf("Cutoff(%s) = %s, want %s", today, got, want)
		}
	}
}
