package tribunals_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/tribunals"
)

func acronymOf(t *testing.T, code string) (string, bool) {
	t.Helper()

	ref, ok := courtref.Parse(code)
	if !ok {
		t.Fatalf("invalid J.TR %q", code)
	}

	return tribunals.DJENAcronym(ref)
}

func TestMapsStateCourtsByAlphabeticalStateOrder(t *testing.T) {
	cases := []struct {
		code string
		want string
		ok   bool
	}{
		{"8.01", "TJAC", true}, {"8.03", "TJAP", true}, {"8.04", "TJAM", true},
		{"8.07", "TJDFT", true}, {"8.26", "TJSP", true}, {"8.27", "TJTO", true}, {"8.28", "", false},
	}
	for _, tc := range cases {
		got, ok := acronymOf(t, tc.code)
		if ok != tc.ok || got != tc.want {
			t.Errorf("code=%s got=(%q,%v) want=(%q,%v)", tc.code, got, ok, tc.want, tc.ok)
		}
	}
}

func TestMapsFederalLabourElectoralMilitaryAndSuperiorCourts(t *testing.T) {
	cases := []struct {
		code string
		want string
		ok   bool
	}{
		{"4.03", "TRF3", true}, {"4.07", "", false}, {"5.02", "TRT2", true}, {"5.14", "TRT14", true},
		{"5.00", "TST", true}, {"6.26", "TRE-SP", true}, {"6.00", "TSE", true}, {"9.13", "TJMMG", true},
		{"9.21", "TJMRS", true}, {"9.26", "TJMSP", true}, {"9.01", "", false}, {"3.00", "STJ", true}, {"1.00", "", false},
	}
	for _, tc := range cases {
		got, ok := acronymOf(t, tc.code)
		if ok != tc.ok || got != tc.want {
			t.Errorf("code=%s got=(%q,%v) want=(%q,%v)", tc.code, got, ok, tc.want, tc.ok)
		}
	}
}
