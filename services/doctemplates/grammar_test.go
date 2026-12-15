package doctemplates

import (
	"strings"
	"testing"
)

func TestParsesFieldsConditionalsAndClauseRefs(t *testing.T) {
	t.Parallel()
	parsed, err := Parse(
		"Cliente: {{cliente.nome}}. {{#se processo.numero}}Processo {{processo.numero}}.{{/se}} {{clausula:7}}",
		ContextTemplate,
	)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if _, ok := parsed.Fields["cliente.nome"]; !ok {
		t.Fatal("expected cliente.nome")
	}
	if _, ok := parsed.Fields["processo.numero"]; !ok {
		t.Fatal("expected processo.numero")
	}
	if len(parsed.ClauseRefs) != 1 || parsed.ClauseRefs[0] != 7 {
		t.Fatalf("unexpected clause refs: %v", parsed.ClauseRefs)
	}
}

func TestRejectsUnknownFieldsAndBadMarkers(t *testing.T) {
	t.Parallel()
	bad := []string{"{{campo.inexistente}}", "{{cliente.nome", "{{ {{cliente.nome}}", "{{}}", "   "}
	for _, src := range bad {
		if _, err := Parse(src, ContextTemplate); err == nil {
			t.Fatalf("expected error for %q", src)
		}
	}
}

func TestRejectsUnbalancedConditionals(t *testing.T) {
	t.Parallel()
	bad := []string{"{{#se cliente.nome}}x", "x{{/se}}", "{{#secliente.nome}}x{{/se}}"}
	for _, src := range bad {
		if _, err := Parse(src, ContextTemplate); err == nil {
			t.Fatalf("expected error for %q", src)
		}
	}
}

func TestCapsNestingDepth(t *testing.T) {
	t.Parallel()
	deep := "{{#se cliente.nome}}{{#se cliente.nome}}{{#se cliente.nome}}x{{/se}}{{/se}}{{/se}}"
	if _, err := Parse(deep, ContextTemplate); err == nil {
		t.Fatal("expected depth error")
	}
	ok := "{{#se cliente.nome}}{{#se cliente.nome}}x{{/se}}{{/se}}"
	if _, err := Parse(ok, ContextTemplate); err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
}

func TestClausesCannotReferenceClauses(t *testing.T) {
	t.Parallel()
	if _, err := Parse("{{clausula:3}}", ContextClause); err == nil {
		t.Fatal("expected clause recursion error")
	}
	if _, err := Parse("{{clausula:0}}", ContextTemplate); err == nil {
		t.Fatal("expected invalid clause id 0")
	}
	if _, err := Parse("{{clausula:abc}}", ContextTemplate); err == nil {
		t.Fatal("expected invalid clause id abc")
	}
}

func TestCapsSizeAndNodeCount(t *testing.T) {
	t.Parallel()
	big := strings.Repeat("a", MaxSourceBytes+1)
	if _, err := Parse(big, ContextTemplate); err == nil {
		t.Fatal("expected oversize error")
	}
	many := strings.Repeat("{{cliente.nome}}", MaxNodes+1)
	if _, err := Parse(many, ContextTemplate); err == nil {
		t.Fatal("expected node count error")
	}
}

func TestValuesAreEscapedAndNeverReparsed(t *testing.T) {
	t.Parallel()
	parsed, err := Parse("Nome: {{cliente.nome}}", ContextTemplate)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	vals := Values{"cliente.nome": "{{processo.numero}} <script>"}
	out, err := Render(parsed.Nodes, vals, nil)
	if err != nil {
		t.Fatalf("render error: %v", err)
	}
	if out != "Nome: {{processo.numero}} <script>" {
		t.Fatalf("got %q", out)
	}
}

func TestConditionalsHideBlocksWithoutValues(t *testing.T) {
	t.Parallel()
	parsed, err := Parse("A{{#se processo.numero}} [{{processo.numero}}]{{/se}}B", ContextTemplate)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	out, err := Render(parsed.Nodes, Values{}, nil)
	if err != nil || out != "AB" {
		t.Fatalf("got %q, err=%v", out, err)
	}
	out, err = Render(parsed.Nodes, Values{"processo.numero": "123"}, nil)
	if err != nil || out != "A [123]B" {
		t.Fatalf("got %q, err=%v", out, err)
	}
}

func TestListsMissingFieldsButNotAbsentConditionals(t *testing.T) {
	t.Parallel()
	parsed, err := Parse("{{cliente.nome}}{{#se processo.numero}}{{processo.numero}}{{/se}}", ContextTemplate)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	missing := MissingFields(parsed.Nodes, Values{})
	if len(missing) != 1 {
		t.Fatalf("expected 1 missing, got %v", missing)
	}
	if _, ok := missing["cliente.nome"]; !ok {
		t.Fatalf("expected cliente.nome in %v", missing)
	}
}

func TestSanitizesControlCharactersAndLength(t *testing.T) {
	t.Parallel()
	got, err := SanitizeValue("  a\x00b\n ")
	if err != nil || got != "a b" {
		t.Fatalf("got %q, err=%v", got, err)
	}
	if _, err := SanitizeValue(strings.Repeat("x", MaxValueChars+1)); err == nil {
		t.Fatal("expected length error")
	}
}

func TestClauseBodiesRenderInline(t *testing.T) {
	t.Parallel()
	clause, err := Parse("Foro: {{processo.tribunal}}", ContextClause)
	if err != nil {
		t.Fatalf("clause parse: %v", err)
	}
	tmpl, err := Parse("Início {{clausula:9}} fim", ContextTemplate)
	if err != nil {
		t.Fatalf("template parse: %v", err)
	}
	clauses := map[int64][]Node{9: clause.Nodes}
	out, err := Render(tmpl.Nodes, Values{"processo.tribunal": "TJSP"}, clauses)
	if err != nil || out != "Início Foro: TJSP fim" {
		t.Fatalf("got %q, err=%v", out, err)
	}
}
