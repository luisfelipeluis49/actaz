package doctemplates

import "testing"

func TestMasksDocumentsToLastFour(t *testing.T) {
	t.Parallel()
	if got := MaskDocument("12345678901"); got != "••••8901" {
		t.Fatalf("got %q, want %q", got, "••••8901")
	}
}

func TestCatalogueNamesAreUniqueAndKnown(t *testing.T) {
	t.Parallel()
	seen := make(map[string]struct{}, len(Fields))
	for _, f := range Fields {
		if _, dup := seen[f.Name]; dup {
			t.Fatalf("duplicate field %q", f.Name)
		}
		seen[f.Name] = struct{}{}
	}
	if !IsKnownField(FieldClientName) {
		t.Fatal("expected cliente.nome to be known")
	}
	if IsKnownField("cliente.senha") {
		t.Fatal("expected cliente.senha to be unknown")
	}
}
