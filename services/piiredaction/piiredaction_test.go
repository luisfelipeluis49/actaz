package piiredaction_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/services/piiredaction"
)

func redacted(text string) string { return piiredaction.Redact(text, piiredaction.NewMap()) }

func recall(t *testing.T, label string, positives []positive) int {
	t.Helper()
	hits := 0
	for _, p := range positives {
		if out := redacted(p.text); !strings.Contains(out, p.value) && out != p.text {
			hits++
		}
	}
	for _, negative := range negatives {
		if negative[0] == label && redacted(negative[1]) != negative[1] {
			t.Errorf("%s false positive: %q", label, negative[1])
		}
	}

	return hits
}

func allFixtures() map[string][]positive {
	return map[string][]positive{
		"CPF": cpfFixture, "CNPJ": cnpjFixture, "CNJ": cnjFixture,
		"OAB": oabFixture, "EMAIL": emailFixture, "PHONE": phoneFixture,
	}
}

func TestFixtureRecallAndFalsePositivesPerRecognizer(t *testing.T) {
	t.Parallel()
	for label, positives := range allFixtures() {
		if hits := recall(t, label, positives); hits != len(positives) {
			t.Errorf("%s recall %d/%d", label, hits, len(positives))
		}
	}
}

func TestEachPositiveUsesTheRightPlaceholderKind(t *testing.T) {
	t.Parallel()
	for tag, positives := range allFixtures() {
		for _, p := range positives {
			if !strings.Contains(redacted(p.text), fmt.Sprintf("[%s_1]", tag)) {
				t.Errorf("%s: %q", tag, p.text)
			}
		}
	}
}

func TestNumberingFollowsFirstAppearanceAndEqualValuesShareAPlaceholder(t *testing.T) {
	t.Parallel()
	m := piiredaction.NewMap()
	text := "A 526.018.159-06, B 083.016.613-05, de novo 526.018.159-06."
	if got := piiredaction.Redact(text, m); got != "A [CPF_1], B [CPF_2], de novo [CPF_1]." {
		t.Fatalf("redacted %q", got)
	}
	if got := piiredaction.Restore("[CPF_2] e [CPF_1]", m); got != "083.016.613-05 e 526.018.159-06" {
		t.Fatalf("restored %q", got)
	}
}

func TestNumberingIsPrefixStableWhenTextIsAppended(t *testing.T) {
	t.Parallel()
	first := "CPF 526.018.159-06 e 083.016.613-05"
	longer := first + ", depois 186.091.390-34"
	if !strings.HasPrefix(redacted(longer), redacted(first)) {
		t.Fatal("numbering changed when text was appended")
	}
}

func TestLiteralPlaceholdersInTheInputNeverRestoreToARealValue(t *testing.T) {
	t.Parallel()
	m := piiredaction.NewMap()
	input := "Texto [CPF_1] e CPF 526.018.159-06 e [LIT_1]"
	out := piiredaction.Redact(input, m)
	if strings.Contains(out, "[CPF_1] e [CPF_1]") {
		t.Fatalf("a literal collided with a real placeholder: %q", out)
	}
	if got := piiredaction.Restore(out, m); got != input {
		t.Fatalf("restored %q", got)
	}
}

func TestUnknownAndRestoredPlaceholdersAreLeftAlone(t *testing.T) {
	t.Parallel()
	m := piiredaction.NewMap()
	piiredaction.Redact("CPF 526.018.159-06", m)
	if got := piiredaction.Restore("[CPF_9] [CNJ_1] [CPF_1]", m); got != "[CPF_9] [CNJ_1] 526.018.159-06" {
		t.Fatalf("restored %q", got)
	}
}

func TestRestoringIsASinglePass(t *testing.T) {
	t.Parallel()
	m := piiredaction.NewMap()
	piiredaction.Redact("[CPF_1] e CPF 526.018.159-06", m)
	// The first original is the literal text "[CPF_1]"; restoring it must not chain into the real CPF.
	if got := piiredaction.Restore("[LIT_1]", m); got != "[CPF_1]" {
		t.Fatalf("restored %q", got)
	}
}

func TestTextWithoutIdentifiersIsUnchanged(t *testing.T) {
	t.Parallel()
	text := "Prazo de 15 dias úteis (art. 219 do CPC) para o recurso, em 10/12/2026."
	if redacted(text) != text {
		t.Fatalf("changed: %q", redacted(text))
	}
}
