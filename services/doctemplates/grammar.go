// Package doctemplates implements clause & template versioning, merge-field
// grammar, deterministic PDF rendering, and Vault draft generation (#66, ADR 0066).
package doctemplates

import (
	"fmt"
	"strconv"
	"strings"
	"unicode"
)

// Grammar size and nesting bounds.
const (
	MaxSourceBytes     = 65_536
	MaxClauseBodyBytes = 20_000
	MaxNodes           = 2_000
	MaxDepth           = 2
	MaxClauseRefs      = 50
	MaxValueChars      = 2_000
	MaxOutputBytes     = 512 * 1024
)

// ParseContext distinguishes template bodies from clause bodies.
type ParseContext int

const (
	// ContextTemplate allows {{clausula:<id>}} references.
	ContextTemplate ParseContext = iota
	// ContextClause forbids {{clausula:<id>}} references to prevent recursion.
	ContextClause
)

// NodeKind identifies an AST node in a parsed template or clause.
type NodeKind int

const (
	NodeText NodeKind = iota
	NodeField
	NodeIf
	NodeClause
)

// Node is one element of a parsed template or clause AST.
type Node struct {
	Kind     NodeKind
	Text     string
	Field    string
	Body     []Node
	ClauseID int64
}

// Parsed holds the AST, referenced field names, and referenced clause IDs.
type Parsed struct {
	Nodes      []Node
	Fields     map[string]struct{}
	ClauseRefs []int64
}

// GrammarError is a pt-BR validation error from parsing or rendering.
type GrammarError struct {
	Message string
}

func (e GrammarError) Error() string { return e.Message }

func failParse(msg string) error { return GrammarError{Message: msg} }

type parseState struct {
	context   ParseContext
	frames    []ifFrame
	root      []Node
	parsed    Parsed
	nodeCount int
}

type ifFrame struct {
	field string
	body  []Node
}

// Parse parses a template or clause body, rejecting anything outside the grammar.
func Parse(source string, ctx ParseContext) (Parsed, error) {
	if err := checkSourceBounds(source, ctx); err != nil {
		return Parsed{}, err
	}
	st := &parseState{
		context: ctx,
		parsed:  Parsed{Fields: make(map[string]struct{})},
	}

	return st.run(source)
}

func checkSourceBounds(source string, ctx ParseContext) error {
	limit := MaxSourceBytes
	if ctx == ContextClause {
		limit = MaxClauseBodyBytes
	}
	if strings.TrimSpace(source) == "" {
		return failParse("O texto do modelo não pode ficar vazio.")
	}
	if len(source) > limit {
		return failParse("O texto excede o tamanho máximo permitido.")
	}

	return nil
}

func (s *parseState) run(rest string) (Parsed, error) {
	for open := strings.Index(rest, "{{"); open >= 0; open = strings.Index(rest, "{{") {
		if err := s.pushText(rest[:open]); err != nil {
			return Parsed{}, err
		}
		next, err := s.stepToken(rest[open+2:])
		if err != nil {
			return Parsed{}, err
		}
		rest = next
	}

	return s.finish(rest)
}

func (s *parseState) stepToken(afterOpen string) (string, error) {
	token, next, err := readToken(afterOpen)
	if err != nil {
		return "", err
	}

	return next, s.handleToken(token)
}

func readToken(afterOpen string) (string, string, error) {
	closeIdx := strings.Index(afterOpen, "}}")
	if closeIdx < 0 {
		return "", "", failParse("Marcador sem fechamento '}}'.")
	}

	return strings.TrimSpace(afterOpen[:closeIdx]), afterOpen[closeIdx+2:], nil
}

func (s *parseState) finish(rest string) (Parsed, error) {
	if err := s.pushText(rest); err != nil {
		return Parsed{}, err
	}
	if len(s.frames) > 0 {
		return Parsed{}, failParse("Bloco '{{#se}}' sem fechamento '{{/se}}'.")
	}
	s.parsed.Nodes = s.root

	return s.parsed, nil
}

func (s *parseState) pushText(text string) error {
	if text == "" {
		return nil
	}

	return s.pushNode(Node{Kind: NodeText, Text: text})
}

func (s *parseState) handleToken(token string) error {
	if strings.HasPrefix(token, "#se") {
		return s.openIf(strings.TrimPrefix(token, "#se"))
	}
	if token == "/se" {
		return s.closeIf()
	}
	if strings.HasPrefix(token, "clausula:") {
		return s.pushClause(strings.TrimPrefix(token, "clausula:"))
	}

	return s.pushField(token)
}

func (s *parseState) openIf(raw string) error {
	if raw == "" || !unicode.IsSpace(rune(raw[0])) {
		return failParse("Use '{{#se campo}}' para abrir um bloco condicional.")
	}
	field := strings.TrimSpace(raw)
	if !IsKnownField(field) {
		return failParse(fmt.Sprintf("Campo de mesclagem desconhecido: %s.", field))
	}
	if len(s.frames) >= MaxDepth {
		return failParse("Blocos condicionais aninhados demais.")
	}
	s.parsed.Fields[field] = struct{}{}
	s.frames = append(s.frames, ifFrame{field: field})
	s.nodeCount++

	return nil
}

func (s *parseState) closeIf() error {
	if len(s.frames) == 0 {
		return failParse("Bloco '{{/se}}' sem abertura correspondente.")
	}
	top := s.frames[len(s.frames)-1]
	s.frames = s.frames[:len(s.frames)-1]

	return s.pushNode(Node{Kind: NodeIf, Field: top.field, Body: top.body})
}

func (s *parseState) pushClause(rawID string) error {
	if s.context == ContextClause {
		return failParse("Cláusulas não podem referenciar outras cláusulas.")
	}
	id, err := strconv.ParseInt(strings.TrimSpace(rawID), 10, 64)
	if err != nil || id <= 0 {
		return failParse("Referência de cláusula inválida.")
	}
	if len(s.parsed.ClauseRefs) >= MaxClauseRefs {
		return failParse("Modelo com cláusulas demais.")
	}
	s.parsed.ClauseRefs = append(s.parsed.ClauseRefs, id)

	return s.pushNode(Node{Kind: NodeClause, ClauseID: id})
}

func (s *parseState) pushField(token string) error {
	if token == "" || strings.ContainsAny(token, "{}") {
		return failParse("Marcador inválido.")
	}
	if !IsKnownField(token) {
		return failParse(fmt.Sprintf("Campo de mesclagem desconhecido: %s.", token))
	}
	s.parsed.Fields[token] = struct{}{}

	return s.pushNode(Node{Kind: NodeField, Field: token})
}

func (s *parseState) pushNode(node Node) error {
	s.nodeCount++
	if s.nodeCount > MaxNodes {
		return failParse("Modelo com elementos demais.")
	}
	if n := len(s.frames); n > 0 {
		s.frames[n-1].body = append(s.frames[n-1].body, node)

		return nil
	}
	s.root = append(s.root, node)

	return nil
}

// Values maps merge-field names to their resolved or typed values.
type Values = map[string]string

// MissingFields returns fields used outside hidden conditional blocks that have no value.
func MissingFields(nodes []Node, values Values) map[string]struct{} {
	missing := make(map[string]struct{})
	collectMissing(nodes, values, missing)

	return missing
}

func collectMissing(nodes []Node, values Values, missing map[string]struct{}) {
	for _, node := range nodes {
		if node.Kind == NodeField && !hasValue(values, node.Field) {
			missing[node.Field] = struct{}{}
		}
		if node.Kind == NodeIf && hasValue(values, node.Field) {
			collectMissing(node.Body, values, missing)
		}
	}
}

func hasValue(values Values, field string) bool {
	return values[field] != ""
}

// Render renders parsed nodes to plain text without reparsing substituted values.
func Render(nodes []Node, values Values, clauses map[int64][]Node) (string, error) {
	var out strings.Builder
	if err := renderInto(nodes, values, clauses, &out); err != nil {
		return "", err
	}

	return out.String(), nil
}

func renderInto(nodes []Node, values Values, clauses map[int64][]Node, out *strings.Builder) error {
	for _, node := range nodes {
		if err := renderNode(node, values, clauses, out); err != nil {
			return err
		}
		if out.Len() > MaxOutputBytes {
			return failParse("O documento gerado excede o tamanho máximo permitido.")
		}
	}

	return nil
}

func renderNode(node Node, values Values, clauses map[int64][]Node, out *strings.Builder) error {
	switch node.Kind {
	case NodeText:
		out.WriteString(node.Text)
	case NodeField:
		out.WriteString(values[node.Field])
	case NodeIf:
		if hasValue(values, node.Field) {
			return renderInto(node.Body, values, nil, out)
		}
	case NodeClause:
		return renderClauseNode(node.ClauseID, values, clauses, out)
	}

	return nil
}

func renderClauseNode(clauseID int64, values Values, clauses map[int64][]Node, out *strings.Builder) error {
	body, ok := clauses[clauseID]
	if !ok {
		return failParse("Cláusula referenciada não encontrada.")
	}

	return renderInto(body, values, nil, out)
}

// SanitizeValue replaces control characters with spaces, trims whitespace, and caps rune length.
func SanitizeValue(raw string) (string, error) {
	cleaned := strings.Map(func(r rune) rune {
		if unicode.IsControl(r) {
			return ' '
		}
		return r
	}, raw)
	cleaned = strings.TrimSpace(cleaned)
	if len([]rune(cleaned)) > MaxValueChars {
		return "", failParse("Valor preenchido longo demais.")
	}

	return cleaned, nil
}
