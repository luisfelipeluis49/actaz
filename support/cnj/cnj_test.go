package cnj_test

import (
	"errors"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/cnj"
)

// Vectors computed independently (Python arbitrary-precision ints) with the
// Res. CNJ 65/2008 Anexo VIII formula, DD = 98 - (NNNNNNNAAAAJTROOOO00 mod 97).
var valid = []string{
	"1000123-35.2024.8.26.0100",
	"0001234-32.2023.5.02.0001",
	"5000001-34.2025.4.03.6100",
	"0000001-47.2010.1.00.0000",
	"1234567-33.2019.8.26.0053",
}

func TestAcceptsValidMaskedNumbersResCnj652008AnexoVIIIItemVI(t *testing.T) {
	t.Parallel()

	for _, input := range valid {
		n, err := cnj.Parse(input)
		if err != nil || n.String() != input {
			t.Errorf("%s: got %q, %v", input, n.String(), err)
		}
	}
}

func TestNormalizesUnmaskedDigitsToTheArt1Mask(t *testing.T) {
	t.Parallel()

	n, err := cnj.Parse("10001233520248260100")
	if err != nil || n.String() != "1000123-35.2024.8.26.0100" || n.Segment() != 8 {
		t.Errorf("got %q segment %d, %v", n.String(), n.Segment(), err)
	}
}

func TestTrimsSurroundingWhitespace(t *testing.T) {
	t.Parallel()

	if _, err := cnj.Parse("  1000123-35.2024.8.26.0100 "); err != nil {
		t.Error(err)
	}
}

func TestRejectsWrongCheckDigitsAnexoVIIIItemVI(t *testing.T) {
	t.Parallel()

	for _, input := range []string{"1000123-36.2024.8.26.0100", "1000123-00.2024.8.26.0100", "0001234-23.2023.5.02.0001",
		"5000001-34.2025.4.03.6101", "10001233620248260100"} {
		if _, err := cnj.Parse(input); !errors.Is(err, cnj.ErrCheckDigits) {
			t.Errorf("%s: got %v, want the check-digit error", input, err)
		}
	}
}

func TestRejectsMalformedLayoutsArt1(t *testing.T) {
	t.Parallel()

	for _, input := range []string{"", "123", "1000123-35.2024.8.26", "1000123-35.2024.8.26.01000", "100012-35.2024.8.26.0100",
		"1000123.35.2024.8.26.0100", "1000123-35.2024.826.0100", "1000123-3A.2024.8.26.0100", "1000123352024826010",
		"100012335202482601000"} {
		if _, err := cnj.Parse(input); !errors.Is(err, cnj.ErrFormat) {
			t.Errorf("%q: got %v, want the format error", input, err)
		}
	}
}

func TestComputesCheckDigitsPerAnexoVIIIItemsIIToIV(t *testing.T) {
	t.Parallel()

	if got, ok := cnj.CheckDigitsFor("1000123", "2024", "8", "26", "0100"); !ok || got != 35 {
		t.Errorf("got %d %v, want 35", got, ok)
	}
	if got, ok := cnj.CheckDigitsFor("0000001", "2010", "1", "00", "0000"); !ok || got != 47 {
		t.Errorf("got %d %v, want 47", got, ok)
	}
	if _, ok := cnj.CheckDigitsFor("123", "2024", "8", "26", "0100"); ok {
		t.Error("a short field must be refused")
	}
}
