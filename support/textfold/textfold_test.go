package textfold_test

import (
	"slices"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/textfold"
)

func TestWordsFoldAccentsCaseAndPunctuation(t *testing.T) {
	t.Parallel()

	for input, want := range map[string][]string{
		"  Árvore,   Comércio S/A.  ": {"arvore", "comercio", "s", "a"},
		"João d’Ávila":                {"joao", "d", "avila"},
		"Companhia Árvore":           {"companhia", "arvore"},
		"":                            nil,
	} {
		if got := textfold.Words(input); !slices.Equal(got, want) {
			t.Errorf("Words(%q) = %v, want %v", input, got, want)
		}
	}
}
