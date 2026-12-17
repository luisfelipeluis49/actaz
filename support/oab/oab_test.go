package oab_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/support/oab"
)

func isSection(input string) bool { return oab.NormalizeSection(input) == input }

func assertNumber(t *testing.T, input, want string) {
	t.Helper()

	if got := oab.NormalizeNumber(input); got != want {
		t.Fatalf("NormalizeNumber(%q) = %q, want %q", input, got, want)
	}
}

func TestThereAre27SectionsOnePerStateAndTheFederalDistrict(t *testing.T) {
	t.Parallel()

	if len(oab.Sections) != 27 {
		t.Fatalf("sections = %d", len(oab.Sections))
	}

	// The Rust is_oab_section is exact: lowercase is not a section.
	if !isSection("DF") || !isSection("SP") || isSection("XX") || isSection("sp") {
		t.Fatal("exact section check wrong")
	}
}

func TestNormalizesNumbersForMatching(t *testing.T) {
	t.Parallel()

	for input, want := range map[string]string{
		"123456": "123456", " 012.345 ": "12345", "12345a": "12345A", "": "", "000": "", "12a45": "", "12345678": "",
	} {
		assertNumber(t, input, want)
	}
}

// #81 B11, live DJEN check of 03/12/2026.
func TestKeepsTheRegistrationSuffixSeenInDjen(t *testing.T) {
	t.Parallel()

	assertNumber(t, "99999B", "99999B")
	assertNumber(t, "99999b", "99999B")

	if oab.NormalizeNumber("99999B") == oab.NormalizeNumber("99999") {
		t.Fatal("suffix must stay significant")
	}

	if oab.NormalizeNumber("0999001") != oab.NormalizeNumber("999001") {
		t.Fatal("zero padding must not matter")
	}

	if oab.NormalizeSection("SP") != "SP" || oab.NormalizeSection("sp") != "SP" {
		t.Fatal("section case must not matter")
	}
}

func TestNormalizesTheFormatsSeenInTheDjenSample(t *testing.T) {
	t.Parallel()

	assertNumber(t, "0999001", "999001")
	assertNumber(t, "999.001", "999001")
	assertNumber(t, "0012345a", "12345A")
	assertNumber(t, "12.345-A", "12345A")
	assertNumber(t, "12345/A", "12345A")

	for _, notANumber := range []string{"A12345", "12345AB", "SP 12345"} {
		assertNumber(t, notANumber, "")
	}
}

func TestNormalizesSections(t *testing.T) {
	t.Parallel()

	if oab.NormalizeSection(" sp ") != "SP" || oab.NormalizeSection("ZZ") != "" {
		t.Fatal("sections wrong")
	}
}
