package piiredaction

import (
	"bytes"
	"encoding/json"
	"strconv"
	"strings"
)

// kind is what a placeholder stands for; literal escapes placeholder-shaped
// text that was already in the input.
type kind int

const (
	kindCPF kind = iota
	kindCNPJ
	kindOAB
	kindCNJ
	kindEmail
	kindPhone
	kindLiteral
)

var allKinds = [...]kind{kindCPF, kindCNPJ, kindOAB, kindCNJ, kindEmail, kindPhone, kindLiteral}

var tags = map[kind]string{
	kindCPF: "CPF", kindCNPJ: "CNPJ", kindOAB: "OAB", kindCNJ: "CNJ",
	kindEmail: "EMAIL", kindPhone: "PHONE", kindLiteral: "LIT",
}

type valueKey struct {
	kind  kind
	value string
}

// PlaceholderMap maps placeholders to the original text, numbered per kind by
// first appearance. It holds real personal data and lives for one provider call.
type PlaceholderMap struct {
	originals map[string]string
	byValue   map[valueKey]string
	counters  map[kind]int
}

// NewMap returns an empty map.
func NewMap() *PlaceholderMap {
	return &PlaceholderMap{
		originals: map[string]string{}, byValue: map[valueKey]string{}, counters: map[kind]int{},
	}
}

func (m *PlaceholderMap) placeholderFor(k kind, value string) string {
	key := valueKey{k, value}
	if existing, ok := m.byValue[key]; ok {
		return existing
	}
	m.counters[k]++
	placeholder := "[" + tags[k] + "_" + strconv.Itoa(m.counters[k]) + "]"
	m.originals[placeholder] = value
	m.byValue[key] = placeholder

	return placeholder
}

// Redact replaces every recognised identifier in text with a placeholder
// recorded in m.
func Redact(text string, m *PlaceholderMap) string {
	var out strings.Builder
	cursor := 0
	for _, span := range findSpans(text) {
		out.WriteString(text[cursor:span.start])
		out.WriteString(m.placeholderFor(span.kind, text[span.start:span.end]))
		cursor = span.end
	}
	out.WriteString(text[cursor:])

	return out.String()
}

// Restore is a single pass: placeholders known to m become their original text.
// Unknown ones (a model invention) stay untouched and restored text is never
// scanned again.
func Restore(text string, m *PlaceholderMap) string { return restoreWith(text, m, false) }

// restoreWith is Restore; with jsonMode every original is JSON string-escaped
// so structured output stays valid.
func restoreWith(text string, m *PlaceholderMap, jsonMode bool) string {
	var out strings.Builder
	cursor := 0
	for _, span := range placeholderSpans(text) {
		original, ok := m.originals[text[span[0]:span[1]]]
		if !ok {
			continue
		}
		out.WriteString(text[cursor:span[0]])
		out.WriteString(escapeIf(original, jsonMode))
		cursor = span[1]
	}
	out.WriteString(text[cursor:])

	return out.String()
}

func escapeIf(original string, jsonMode bool) string {
	if !jsonMode {
		return original
	}
	var buf bytes.Buffer
	encoder := json.NewEncoder(&buf)
	encoder.SetEscapeHTML(false)
	_ = encoder.Encode(original)

	return strings.Trim(strings.TrimSuffix(buf.String(), "\n"), `"`)
}
