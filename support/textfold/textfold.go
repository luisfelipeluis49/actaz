// Package textfold folds text for comparison: accents and punctuation are
// removed and letters lower-cased, so "Árvore, Comércio S/A." compares equal
// to "arvore comercio s a".
package textfold

import (
	"strings"
	"unicode"

	"golang.org/x/text/unicode/norm"
)

// Words returns the words of text after NFKD decomposition, with combining
// marks dropped, letters and digits lower-cased and every other rune read as a
// separator.
func Words(text string) []string {
	var folded strings.Builder
	for _, r := range norm.NFKD.String(text) {
		if keep, ok := fold(r); ok {
			folded.WriteRune(keep)
		}
	}

	return strings.Fields(folded.String())
}

// fold maps one rune: dropped (false), kept lower-cased, or a space.
func fold(r rune) (rune, bool) {
	switch {
	case unicode.Is(unicode.Mn, r):
		return 0, false
	case unicode.IsLetter(r) || unicode.IsNumber(r):
		return unicode.ToLower(r), true
	}

	return ' ', true
}
