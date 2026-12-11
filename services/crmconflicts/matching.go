// Package crmconflicts screens a lead or an opportunity against the firm's
// clients, opposing parties and former clients (CRM conflict check, EOAB art.
// 34 and CED art. 20). Matching is deterministic and runs on normalized text.
package crmconflicts

import (
	"slices"
	"strings"

	"github.com/luisfelipeluis49/actaz/support/textfold"
)

// corporateSuffixes are removed from the end of a folded name, longest first.
// Folding turns "S/A." into "s a" and "L.T.D.A." into "l t d a", so those
// spellings are word sequences; "SA", "ME", "EPP" and "Ltda" fold to one word.
// This is the Rust oracle's list (normalize_name), checked word for word.
var corporateSuffixes = [][]string{
	{"l", "t", "d", "a"}, {"sociedade", "anonima"}, {"s", "a"},
	{"ltda"}, {"limitada"}, {"sa"}, {"me"}, {"epp"}, {"eireli"},
}

// NormalizeName folds a name and drops corporate suffixes (Ltda, S/A, SA, ME,
// EPP, Eireli), repeatedly, so "Árvore Comércio S/A." and "arvore comercio"
// are the same party. A name that is only suffixes folds to "".
func NormalizeName(name string) string {
	words := textfold.Words(name)
	for {
		trimmed, ok := dropSuffix(words)
		if !ok {
			return strings.Join(words, " ")
		}

		words = trimmed
	}
}

// dropSuffix removes one trailing corporate suffix.
func dropSuffix(words []string) ([]string, bool) {
	for _, suffix := range corporateSuffixes {
		if len(words) >= len(suffix) && slices.Equal(words[len(words)-len(suffix):], suffix) {
			return words[:len(words)-len(suffix)], true
		}
	}

	return words, false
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
	if len(f) == 0 || len(other) == 0 {
		return false
	}

	shared := 0
	for t := range f {
		if _, ok := other[t]; ok {
			shared++
		}
	}

	total := len(f) + len(other) - shared

	return shared*5 >= total*3
}
