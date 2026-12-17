package piiredaction

import "strings"

// literalSpans escapes placeholder-shaped tokens found in the input, so they
// can never restore to a wrong value.
func literalSpans(text string) []span {
	spans := []span{}
	for _, found := range placeholderSpans(text) {
		spans = append(spans, span{found[0], found[1], kindLiteral})
	}

	return spans
}

// placeholderSpans returns the byte ranges of every [TAG_n] token in text.
func placeholderSpans(text string) [][2]int {
	spans := [][2]int{}
	for start := 0; start < len(text); start++ {
		if text[start] != '[' {
			continue
		}
		if size, ok := tokenEnd(text[start:]); ok {
			spans = append(spans, [2]int{start, start + size})
		}
	}

	return spans
}

func tokenEnd(rest string) (int, bool) {
	closing := strings.IndexByte(rest, ']')
	if closing < 0 {
		return 0, false
	}
	inner := rest[1:closing]
	cut := strings.LastIndexByte(inner, '_')
	if cut < 0 {
		return 0, false
	}
	if !knownTag(inner[:cut]) || !isCounter(inner[cut+1:]) {
		return 0, false
	}

	return closing + 1, true
}

func isCounter(number string) bool {
	if number == "" || len(number) > 6 {
		return false
	}
	for i := 0; i < len(number); i++ {
		if !isDigit(number[i]) {
			return false
		}
	}

	return true
}

func knownTag(tag string) bool {
	for _, k := range allKinds {
		if tags[k] == tag {
			return true
		}
	}

	return false
}
