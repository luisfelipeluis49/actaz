package piiredaction

import "strings"

// The character set excludes quotes and backslashes, so a restored address
// can never break JSON string syntax.
func isLocal(b byte) bool {
	return isDigit(b) || isAlpha(b) || strings.IndexByte("._%+-", b) >= 0
}

func isDomain(b byte) bool { return isDigit(b) || isAlpha(b) || b == '.' || b == '-' }

func emailSpans(text string) []span {
	spans := []span{}
	for at := 0; at < len(text); at++ {
		if text[at] != '@' {
			continue
		}
		if found, ok := emailAround(text, at); ok {
			spans = append(spans, found)
		}
	}

	return spans
}

// localStart walks left over local characters, then skips leading dots and hyphens.
func localStart(text string, at int) int {
	start := at
	for start > 0 && isLocal(text[start-1]) {
		start--
	}
	for start < len(text) && (text[start] == '.' || text[start] == '-') {
		start++
	}

	return start
}

// domainEnd walks right over domain characters, then drops trailing dots and hyphens.
func domainEnd(text string, at int) int {
	end := at + 1
	for end < len(text) && isDomain(text[end]) {
		end++
	}
	for end > at+1 && (text[end-1] == '.' || text[end-1] == '-') {
		end--
	}

	return end
}

func emailAround(text string, at int) (span, bool) {
	start, end := localStart(text, at), domainEnd(text, at)
	if start < at && validDomain(text[at+1:end]) {
		return span{start, end, kindEmail}, true
	}

	return span{}, false
}

func validDomain(domain string) bool {
	labels := strings.Split(domain, ".")
	tld := labels[len(labels)-1]
	if !strings.Contains(domain, ".") || len(tld) < 2 {
		return false
	}
	for i := 0; i < len(tld); i++ {
		if !isAlpha(tld[i]) {
			return false
		}
	}
	for _, label := range labels {
		if label == "" || label[0] == '-' {
			return false
		}
	}

	return true
}
