package oab_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/support/oab"
)

func TestThereAre27SectionsOnePerStateAndTheFederalDistrict(t *testing.T) {
	t.Parallel()

	if len(oab.Sections) != 27 || oab.NormalizeSection("DF") == "" || oab.NormalizeSection("XX") != "" {
		t.Fatal("sections wrong")
	}
}

func TestNumbersKeepTheTrailingLetterOfSupplementaryRegistrations(t *testing.T) {
	t.Parallel()

	cases := map[string]string{
		"123456": "123456", " 012.345 ": "12345", "12345a": "12345A", "": "", "000": "", "12a45": "",
		"12345678": "", "0999001": "999001", "999.001": "999001", "12.345-A": "12345A", "12345/A": "12345A",
		"A12345": "", "12345AB": "", "SP 12345": "",
	}
	for input, want := range cases {
		if got := oab.NormalizeNumber(input); got != want {
			t.Fatalf("%q = %q, want %q", input, got, want)
		}
	}

	if oab.NormalizeNumber("99999B") == oab.NormalizeNumber("99999") || oab.NormalizeSection(" sp ") != "SP" {
		t.Fatal("suffix or section normalization wrong")
	}
}
