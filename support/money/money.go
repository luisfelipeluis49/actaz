// Package money parses and formats pt-BR amounts. Money is integer cents
// everywhere in ActaZ (ADR 0008); floats never carry a monetary value.
package money

import (
	"strconv"
	"strings"
)

// groupSize is the digits between thousands separators.
const groupSize = 3

// ParseBRL reads a pt-BR amount a person typed ("R$ 1.234,56", "1234,5",
// "1.000") into cents. The comma is the decimal separator and dots only group
// thousands, so "1.234" is one thousand two hundred and thirty-four reais.
// Negative amounts and more than two decimals are rejected.
func ParseBRL(input string) (int64, bool) {
	text := strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(input), "R$"))
	whole, fraction, _ := strings.Cut(text, ",")
	if whole == "" || len(fraction) > 2 || !digits(fraction) || !groupedOK(whole) {
		return 0, false
	}
	reais, err := strconv.ParseInt(strings.ReplaceAll(whole, ".", ""), 10, 64)
	if err != nil || reais > (1<<62)/100 {
		return 0, false
	}
	cents := int64(0)
	if fraction != "" {
		cents, _ = strconv.ParseInt(fraction+strings.Repeat("0", 2-len(fraction)), 10, 64)
	}

	return reais*100 + cents, true
}

// groupedOK accepts plain digits or digits grouped by dots in threes after a
// leading group of one to three digits.
func groupedOK(whole string) bool {
	groups := strings.Split(whole, ".")
	if len(groups) > 1 {
		if groups[0] == "" || len(groups[0]) > groupSize {
			return false
		}
		for _, g := range groups[1:] {
			if len(g) != groupSize {
				return false
			}
		}
	}
	for _, g := range groups {
		if !digits(g) {
			return false
		}
	}

	return true
}

func digits(s string) bool {
	for _, c := range s {
		if c < '0' || c > '9' {
			return false
		}
	}

	return true
}

// FormatBRL renders cents as "R$ 1.234,56" ("-R$ 1,00" when negative).
func FormatBRL(cents int64) string {
	sign, abs := "", uint64(cents)
	if cents < 0 {
		sign, abs = "-", -uint64(cents)
	}
	whole := strconv.FormatUint(abs/100, 10)
	var grouped strings.Builder
	for i, c := range whole {
		if i > 0 && (len(whole)-i)%groupSize == 0 {
			grouped.WriteByte('.')
		}
		grouped.WriteRune(c)
	}

	return sign + "R$ " + grouped.String() + "," + pad2(abs%100)
}

func pad2(n uint64) string {
	if n < 10 {
		return "0" + strconv.FormatUint(n, 10)
	}

	return strconv.FormatUint(n, 10)
}
