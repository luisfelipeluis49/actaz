// Package oab normalizes OAB registrations (Lei 8.906/1994, Art. 10): one
// section per state plus the Distrito Federal, 27 in all.
package oab

import "strings"

// Sections are the 27 OAB sections, identified by their state code.
var Sections = []string{
	"AC", "AL", "AP", "AM", "BA", "CE", "DF", "ES", "GO", "MA", "MT", "MS", "MG", "PA", "PB",
	"PR", "PE", "PI", "RJ", "RN", "RS", "RO", "RR", "SC", "SP", "SE", "TO",
}

// NormalizeSection returns the uppercase state code, or "" when it is not a section.
func NormalizeSection(input string) string {
	state := strings.ToUpper(strings.TrimSpace(input))
	for _, section := range Sections {
		if section == state {
			return state
		}
	}

	return ""
}

// dropSeparators removes the punctuation people type inside a number.
func dropSeparators(r rune) rune {
	if strings.ContainsRune(".-/ ", r) {
		return -1
	}

	return r
}

// NormalizeNumber returns the canonical matching form: digits without leading
// zeros plus one optional trailing letter, uppercase (DJEN keeps the suffix
// significant, #81 B11). It returns "" for anything that is not a number.
func NormalizeNumber(input string) string {
	compact := strings.ToUpper(strings.Map(dropSeparators, strings.TrimSpace(input)))

	digits, suffix := compact, ""
	if last := len(compact) - 1; last >= 0 && compact[last] >= 'A' && compact[last] <= 'Z' {
		digits, suffix = compact[:last], compact[last:]
	}

	if digits == "" || len(digits) > 7 || strings.Trim(digits, "0123456789") != "" {
		return ""
	}

	if digits = strings.TrimLeft(digits, "0"); digits == "" {
		return ""
	}

	return digits + suffix
}
