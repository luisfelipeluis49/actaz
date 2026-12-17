package piiredaction

import (
	"strings"

	"github.com/luisfelipeluis49/actaz/support/brphone"
)

const (
	phoneMaxLen = 22
	phoneMinLen = 8
)

func isPhoneChar(b byte) bool { return isDigit(b) || strings.IndexByte(" ()-+", b) >= 0 }

// phoneSpans finds Brazilian phone numbers validated by brphone.Normalize.
func phoneSpans(text string) []span {
	spans := []span{}
	for start := 0; start < len(text); start++ {
		opens := isDigit(text[start]) || text[start] == '+' || text[start] == '('
		if !opens || !startsRun(text, start) {
			continue
		}
		if end, ok := longestValidPhone(text, start); ok {
			spans = append(spans, span{start, end, kindPhone})
		}
	}

	return spans
}

// longestValidPhone is the longest candidate from start that ends on a digit
// or ')', is not glued to more digits, and validates.
func longestValidPhone(text string, start int) (int, bool) {
	window := 0
	for start+window < len(text) && window < phoneMaxLen && isPhoneChar(text[start+window]) {
		window++
	}
	for length := window; length >= phoneMinLen; length-- {
		end := start + length
		last := text[end-1]
		clean := (isDigit(last) || last == ')') && !isDigitAt(text, end)
		if clean && brphone.Normalize(text[start:end]) != "" {
			return end, true
		}
	}

	return 0, false
}
