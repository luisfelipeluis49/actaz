package piiredaction

import "sort"

// span is a byte range of the text to redact.
type span struct {
	start, end int
	kind       kind
}

func (s span) length() int { return s.end - s.start }

func priority(k kind) int {
	order := map[kind]int{kindLiteral: 0, kindCNJ: 1, kindCNPJ: 2, kindCPF: 3, kindOAB: 4, kindEmail: 5, kindPhone: 6}

	return order[k]
}

// findSpans returns the non-overlapping spans to redact, in text order.
// Overlaps resolve earliest start first, then longest, then by kind priority.
func findSpans(text string) []span {
	candidates := digitSpans(text)
	candidates = append(candidates, phoneSpans(text)...)
	candidates = append(candidates, emailSpans(text)...)
	candidates = append(candidates, oabSpans(text)...)
	candidates = append(candidates, literalSpans(text)...)
	sort.SliceStable(candidates, func(i, j int) bool { return lessSpan(candidates[i], candidates[j]) })
	accepted := []span{}
	for _, candidate := range candidates {
		if len(accepted) == 0 || candidate.start >= accepted[len(accepted)-1].end {
			accepted = append(accepted, candidate)
		}
	}

	return accepted
}

func lessSpan(a, b span) bool {
	if a.start != b.start {
		return a.start < b.start
	}
	if a.length() != b.length() {
		return a.length() > b.length()
	}

	return priority(a.kind) < priority(b.kind)
}

func isDigit(b byte) bool { return b >= '0' && b <= '9' }

func isAlpha(b byte) bool { return (b >= 'a' && b <= 'z') || (b >= 'A' && b <= 'Z') }

func isDigitAt(text string, i int) bool { return i >= 0 && i < len(text) && isDigit(text[i]) }

// startsRun reports that a digit run starts at i: the previous byte is no digit.
func startsRun(text string, i int) bool { return i == 0 || !isDigit(text[i-1]) }
