package crmconflicts_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
)

func TestNormalizesNamesWithoutTurningSuffixesIntoNames(t *testing.T) {
	t.Parallel()

	for input, want := range map[string]string{
		"  Árvore,   Comércio S/A.  ": "arvore comercio",
		"Ação e Serviços EIRELI — ME": "acao e servicos",
		"Maria Meireles":              "maria meireles",
		"Ltda.   EPP":                 "",
		"João d’Ávila":                "joao d avila",
		"Companhia Árvore L.T.D.A.":  "companhia arvore",
	} {
		if got := crmconflicts.NormalizeName(input); got != want {
			t.Errorf("NormalizeName(%q) = %q, want %q", input, got, want)
		}
	}
}

func TestIdentifiersMatchEvenWhenNamesDiffer(t *testing.T) {
	t.Parallel()

	digest := "digest"
	if kind, ok := crmconflicts.ExactMatch("antigo", &digest, "novo", &digest); !ok || kind != crmconflicts.Document {
		t.Fatalf("got %q %v", kind, ok)
	}

	if kind, ok := crmconflicts.ExactMatch("arvore", nil, "arvore", nil); !ok || kind != crmconflicts.ExactName {
		t.Fatalf("got %q %v", kind, ok)
	}

	if _, ok := crmconflicts.ExactMatch("", nil, "", nil); ok {
		t.Fatal("an empty name never matches")
	}
}

// pg_trgm's default threshold is 0.6; single words and short names match
// exactly only.
func TestSealedNameSimilarityObeysThePostgresThreshold(t *testing.T) {
	t.Parallel()

	mirante := crmconflicts.NewFuzzyName("escritorio mirante")
	if !mirante.IsSimilar(crmconflicts.NewFuzzyName("escritorio miranti")) {
		t.Fatal("one letter apart must be similar")
	}

	for _, name := range []string{"malva", "", "ana", "ana a", "alexandre"} {
		if crmconflicts.NewFuzzyName(name) != nil {
			t.Errorf("%q must not be fuzzy", name)
		}
	}

	if crmconflicts.NewFuzzyName("ana dias") == nil {
		t.Fatal("ana dias must be fuzzy")
	}
}

// Two empty sets share no trigram, and 0/0 must not read as a perfect match.
func TestANilOrEmptyTrigramSetIsNeverSimilar(t *testing.T) {
	t.Parallel()

	mirante := crmconflicts.NewFuzzyName("escritorio mirante")
	var empty crmconflicts.FuzzyName

	if mirante.IsSimilar(nil) || empty.IsSimilar(mirante) || empty.IsSimilar(empty) || mirante.IsSimilar(crmconflicts.FuzzyName{}) {
		t.Fatal("a nil or empty set is never similar")
	}
}
