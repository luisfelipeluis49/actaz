package publications

import (
	"testing"

	"go.laravel.com/date"
)

func TestStripsTagsAndDecodesEntities(t *testing.T) {
	t.Parallel()

	html := "<p>Intima&ccedil;&atilde;o</p><p>Prazo de 15 dias &amp; art. 219<br>CPC</p><script>x</script>"
	if got, want := HTMLToText(html), "Intimação\n\nPrazo de 15 dias & art. 219\nCPC\nx"; got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}

func TestKeepsUnknownEntitiesAndBareAmpersands(t *testing.T) {
	t.Parallel()

	if got, want := HTMLToText("A & B &foo; &#233;"), "A & B &foo; é"; got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}

func TestRedactsQueryKeys(t *testing.T) {
	t.Parallel()

	day := date.Date{Year: 2026, Month: 12, Day: 1}
	oab := Query{Number: "999001", State: "SP", From: day, To: day}
	if got := oab.RedactedKey(); got != "SP/…01" || oab.Kind() != QueryByOAB {
		t.Fatalf("oab key %q kind %q", got, oab.Kind())
	}
	cnj := Query{Digits: "10001233520248260100", From: day, To: day}
	if got := cnj.RedactedKey(); got != "8.26/…0100" || cnj.Kind() != QueryByCaseNumber {
		t.Fatalf("cnj key %q kind %q", got, cnj.Kind())
	}
}
