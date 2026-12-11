// Package cnj parses the CNJ unique case number (numeração única), Res. CNJ
// 65/2008.
//
// Art. 1º: structure NNNNNNN-DD.AAAA.J.TR.OOOO, 20 digits in 6 mandatory
// fields. Art. 1º §2º: DD is a check digit computed with "Módulo 97 Base 10,
// conforme Norma ISO 7064:2003" following Anexo VIII, which moves the check
// digits to the end: N6..N0 A3..A0 J2 T1 R0 O3..O0 D1D0 modulo 97 must equal 1.
// Source: https://atos.cnj.jus.br/files/compilado23285720221017634de539229ab.pdf
// (checked 2026-12-02).
package cnj

import (
	"errors"
	"strings"
)

// Errors of Parse.
var (
	// ErrFormat means the input is not 20 digits in the NNNNNNN-DD.AAAA.J.TR.OOOO layout.
	ErrFormat = errors.New("cnj: not a CNJ number layout")
	// ErrCheckDigits means the digits are well formed but DD fails Anexo VIII item VI.
	ErrCheckDigits = errors.New("cnj: wrong check digits")
)

const (
	totalDigits = 20
	modulus     = 97
	// segmentIndex is the position of the J field (the justice segment).
	segmentIndex = 13
)

// Number is a CNJ number whose format and check digits passed Anexo VIII.
type Number struct{ digits [totalDigits]uint8 }

// field widths of the masked layout, in order: N, DD, AAAA, J, TR, OOOO.
var widths = [...]int{7, 2, 4, 1, 2, 4}

// Parse reads a masked (NNNNNNN-DD.AAAA.J.TR.OOOO) or unmasked (20 digits)
// number. Leading zeros of NNNNNNN must be typed: Art. 1º §1º lets courts hide
// them in their own systems, but accepting short input would make the stored
// number ambiguous.
func Parse(input string) (Number, error) {
	input = strings.TrimSpace(input)
	raw, ok := rawDigits(input)
	if !ok || len(raw) != totalDigits {
		return Number{}, ErrFormat
	}
	var n Number
	copy(n.digits[:], raw)
	if n.reorderedMod97(n.checkDigits()) != 1 {
		return Number{}, ErrCheckDigits
	}

	return n, nil
}

func rawDigits(input string) ([]uint8, bool) {
	if input != "" && allDigits(input) {
		return toDigits(input), true
	}

	return maskedDigits(input)
}

func allDigits(s string) bool {
	for i := 0; i < len(s); i++ {
		if s[i] < '0' || s[i] > '9' {
			return false
		}
	}

	return true
}

func toDigits(s string) []uint8 {
	out := make([]uint8, len(s))
	for i := range s {
		out[i] = s[i] - '0'
	}

	return out
}

// maskedDigits reads NNNNNNN-DD.AAAA.J.TR.OOOO, every field exact in width.
func maskedDigits(input string) ([]uint8, bool) {
	sequential, rest, found := strings.Cut(input, "-")
	parts := strings.Split(rest, ".")
	if !found || len(parts) != len(widths)-1 {
		return nil, false
	}
	var digits []uint8
	for i, field := range append([]string{sequential}, parts...) {
		// widths is N, DD, AAAA, J, TR, OOOO; the layout splits N and DD at "-".
		if len(field) != widths[i] || !allDigits(field) {
			return nil, false
		}
		digits = append(digits, toDigits(field)...)
	}

	return digits, true
}

// CheckDigitsFor computes DD for the other 18 digits, per Anexo VIII items II to
// IV: 98 - (N A J TR O 00 mod 97). ok is false when a field has the wrong width
// or a non-digit.
func CheckDigitsFor(sequential, year, segment, court, origin string) (int, bool) {
	remainder := 0
	for i, field := range []string{sequential, year, segment, court, origin} {
		if len(field) != []int{7, 4, 1, 2, 4}[i] || !allDigits(field) {
			return 0, false
		}
		for _, d := range toDigits(field) {
			remainder = (remainder*10 + int(d)) % modulus
		}
	}

	return modulus + 1 - (remainder*100)%modulus, true
}

// Segment is the J field (Art. 1º §4º): 1 STF, 2 CNJ, 3 STJ, 4 Federal, 5
// Trabalho, 6 Eleitoral, 7 Militar da União, 8 Estados/DF, 9 Militar Estadual.
func (n Number) Segment() int { return int(n.digits[segmentIndex]) }

func (n Number) checkDigits() int { return int(n.digits[7])*10 + int(n.digits[8]) }

func (n Number) reorderedMod97(check int) int {
	remainder := 0
	for _, d := range n.digits[:7] {
		remainder = (remainder*10 + int(d)) % modulus
	}
	for _, d := range n.digits[9:] {
		remainder = (remainder*10 + int(d)) % modulus
	}

	return (remainder*100 + check) % modulus
}

// String renders the Art. 1º mask.
func (n Number) String() string {
	var b strings.Builder
	for i, d := range n.digits {
		b.WriteByte('0' + d)
		switch i {
		case 6:
			b.WriteByte('-')
		case 8, 12, 13, 15:
			b.WriteByte('.')
		}
	}

	return b.String()
}
