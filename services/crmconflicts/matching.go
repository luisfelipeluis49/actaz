// Package crmconflicts screens a lead or an opportunity against the firm's
// clients, opposing parties and former clients (CRM conflict check, EOAB art.
// 34 and CED art. 20). Matching is deterministic and runs on normalized text.
package crmconflicts

import (
	"strings"
	"unicode"

	"golang.org/x/text/unicode/norm"
)

// NormalizeName lower-cases a name, strips accents and punctuation and drops
// corporate suffixes (Ltda, S/A, ME, EPP, Eireli), so "Árvore Comércio S/A."
// and "arvore comercio" are the same party.
func NormalizeName(name string) string {
	var spaced strings.Builder
	for _, r := range norm.NFKD.String(name) {
		if folded := foldRune(r); folded >= 0 {
			spaced.WriteRune(folded)
		}
	}

	words := strings.Fields(spaced.String())
	for {
		trimmed, ok := dropSuffix(words)
		if !ok {
			return strings.Join(words, " ")
		}

		words = trimmed
	}
}

// foldRune keeps letters and digits lower-cased, drops combining marks and
// turns everything else into a space.
func foldRune(r rune) rune {
	switch {
	case unicode.Is(unicode.Mn, r):
		return -1
	case unicode.IsLetter(r) || unicode.IsNumber(r):
		return unicode.ToLower(r)
	}

	return ' '
}

// dropSuffix removes one trailing corporate suffix.
func dropSuffix(words []string) ([]string, bool) {
	n := len(words)
	switch {
	case n >= 4 && strings.Join(words[n-4:], " ") == "l t d a":
		return words[:n-4], true
	case n >= 2 && (strings.Join(words[n-2:], " ") == "s a" || strings.Join(words[n-2:], " ") == "sociedade anonima"):
		return words[:n-2], true
	case n >= 1 && isSuffix(words[n-1]):
		return words[:n-1], true
	}

	return words, false
}

func isSuffix(word string) bool {
	switch word {
	case "ltda", "limitada", "sa", "me", "epp", "eireli":
		return true
	}

	return false
}

// MatchKind says why two parties match.
type MatchKind string

// The three kinds of hit, strongest first.
const (
	Document    MatchKind = "document"
	ExactName   MatchKind = "exact_name"
	SimilarName MatchKind = "similar_name"
)

// ExactMatch compares identifiers first, then normalized names. An empty name
// never matches.
func ExactMatch(name string, document *string, otherName string, otherDocument *string) (MatchKind, bool) {
	if document != nil && otherDocument != nil && *document == *otherDocument {
		return Document, true
	}

	if name != "" && name == otherName {
		return ExactName, true
	}

	return "", false
}

type trigram [3]rune

// FuzzyName holds the trigram set of a normalized name, as PostgreSQL's
// pg_trgm would build it. Sealed names stay in memory only.
type FuzzyName map[trigram]struct{}

// minimumFuzzyLength keeps short single names to exact matching.
const minimumFuzzyLength = 8

// NewFuzzyName builds the set, or nil when the name is too short or a single
// word: those match exactly only.
func NewFuzzyName(name string) FuzzyName {
	if !strings.Contains(name, " ") || len([]rune(name)) < minimumFuzzyLength {
		return nil
	}

	set := FuzzyName{}
	for _, word := range strings.Fields(name) {
		padded := append([]rune{' ', ' '}, []rune(word)...)
		padded = append(padded, ' ')
		for i := 0; i+3 <= len(padded); i++ {
			set[trigram{padded[i], padded[i+1], padded[i+2]}] = struct{}{}
		}
	}

	return set
}

// IsSimilar applies the pg_trgm default threshold: shared/total >= 0.6.
func (f FuzzyName) IsSimilar(other FuzzyName) bool {
	shared := 0
	for t := range f {
		if _, ok := other[t]; ok {
			shared++
		}
	}

	total := len(f) + len(other) - shared

	return shared*5 >= total*3
}
