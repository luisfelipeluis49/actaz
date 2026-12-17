package piiredaction

import (
	"strings"

	"github.com/luisfelipeluis49/actaz/support/oab"
)

// oabSpans finds OAB registrations. There is no check digit, so a match needs
// the OAB keyword next to a valid section (OAB/SP 123.456, OAB 123456/SP).
func oabSpans(text string) []span {
	spans := []span{}
	for start := 0; start+2 < len(text); start++ {
		if !oabKeywordAt(text, start) {
			continue
		}
		if end, ok := registrationEnd(text, start+3); ok {
			spans = append(spans, span{start, end, kindOAB})
		}
	}

	return spans
}

func isAlnum(b byte) bool { return isDigit(b) || isAlpha(b) }

func oabKeywordAt(text string, i int) bool {
	word := len(text)-i >= 3 && strings.EqualFold(text[i:i+3], "OAB")
	before := i == 0 || !isAlnum(text[i-1])
	after := i+3 >= len(text) || !isAlpha(text[i+3])

	return word && before && after
}

func registrationEnd(text string, from int) (int, bool) {
	at := skipNoise(text, from)
	if end, ok := sectionThenNumber(text, at); ok {
		return end, true
	}

	return numberThenSection(text, at)
}

// skipNoise skips the separators and the "nº" marker between the pieces.
func skipNoise(text string, i int) int {
	return skipSeparators(text, skipNumeroMarker(text, skipSeparators(text, i)))
}

func skipSeparators(text string, i int) int {
	for i < len(text) && strings.IndexByte(" /-:.", text[i]) >= 0 {
		i++
	}

	return i
}

// skipNumeroMarker skips n, nº, no., nr° and similar; i is unchanged without a marker.
func skipNumeroMarker(text string, i int) int {
	if i >= len(text) || (text[i] != 'n' && text[i] != 'N') {
		return i
	}
	i++
	for i < len(text) && strings.IndexByte("rRoO.", text[i]) >= 0 {
		i++
	}
	if strings.HasPrefix(text[i:], "º") || strings.HasPrefix(text[i:], "°") {
		i += 2
	}

	return i
}

func sectionAt(text string, i int) (int, bool) {
	if i < 0 || i+2 > len(text) {
		return 0, false
	}
	boundary := i+2 >= len(text) || !isAlpha(text[i+2])
	if boundary && oab.NormalizeSection(text[i:i+2]) != "" {
		return i + 2, true
	}

	return 0, false
}

func numberAt(text string, i int) (int, bool) {
	end := i
	for end < len(text) && (isDigit(text[end]) || (text[end] == '.' && isDigitAt(text, end+1))) {
		end++
	}
	suffix := end < len(text) && isAlpha(text[end]) && (end+1 >= len(text) || !isAlnum(text[end+1]))
	if suffix && end > i {
		end++
	}
	if end > i && oab.NormalizeNumber(text[i:end]) != "" {
		return end, true
	}

	return 0, false
}

func sectionThenNumber(text string, at int) (int, bool) {
	after, ok := sectionAt(text, at)
	if !ok {
		return 0, false
	}

	return numberAt(text, skipNoise(text, after))
}

func numberThenSection(text string, at int) (int, bool) {
	after, ok := numberAt(text, at)
	if !ok {
		return 0, false
	}

	return sectionAt(text, skipNoise(text, after))
}
