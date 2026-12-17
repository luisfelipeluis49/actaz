package piiredaction

import (
	"github.com/luisfelipeluis49/actaz/support/brdocuments"
	"github.com/luisfelipeluis49/actaz/support/cnj"
)

type layout struct {
	pattern string
	kind    kind
	valid   func(string) bool
}

func validCNJ(text string) bool {
	_, err := cnj.Parse(text)

	return err == nil
}

func validCNPJ(text string) bool {
	_, ok := brdocuments.ParseCNPJ(text)

	return ok
}

func validCPF(text string) bool {
	_, ok := brdocuments.ParseCPF(text)

	return ok
}

var layouts = []layout{
	{"ddddddd-dd.dddd.d.dd.dddd", kindCNJ, validCNJ},
	{"dddddddddddddddddddd", kindCNJ, validCNJ},
	{"dd.ddd.ddd/dddd-dd", kindCNPJ, validCNPJ},
	{"dddddddddddddd", kindCNPJ, validCNPJ},
	{"ddd.ddd.ddd-dd", kindCPF, validCPF},
	{"ddddddddddd", kindCPF, validCPF},
}

// digitSpans finds CPF, CNPJ and CNJ candidates: fixed layouts validated by check digits.
func digitSpans(text string) []span {
	spans := []span{}
	for start := 0; start < len(text); start++ {
		if !isDigit(text[start]) || !startsRun(text, start) {
			continue
		}
		for _, l := range layouts {
			if found, ok := matchLayout(text, start, l); ok {
				spans = append(spans, found)
			}
		}
	}

	return spans
}

func matchLayout(text string, start int, l layout) (span, bool) {
	end := start + len(l.pattern)
	if end > len(text) {
		return span{}, false
	}
	for offset := 0; offset < len(l.pattern); offset++ {
		found := text[start+offset]
		if (l.pattern[offset] == 'd' && !isDigit(found)) || (l.pattern[offset] != 'd' && l.pattern[offset] != found) {
			return span{}, false
		}
	}
	if isDigitAt(text, end) || !l.valid(text[start:end]) {
		return span{}, false
	}

	return span{start, end, l.kind}, true
}
