package rag

import "strings"

// extractDocx reads word/document.xml from a DOCX archive and keeps the text
// runs, tabs and line breaks. Entities stay as written, as in the Rust port.
func extractDocx(data []byte) (string, bool) {
	xml, ok := readZipEntry(data, []byte("word/document.xml"))
	if !ok || !validUTF8(xml) {
		return "", false
	}
	text := collectDocxText(tokenizeXML(string(xml)))
	if strings.TrimSpace(text) == "" {
		return "", false
	}

	return text, true
}

func collectDocxText(tokens []xmlToken) string {
	var out strings.Builder
	inText := false
	for _, token := range tokens {
		switch token.kind {
		case tokenStart:
			inText = token.name == "t"
			writeStartMarker(&out, token.name)
		case tokenClose:
			inText = inText && token.name != "t"
			endParagraph(&out, token.name)
		case tokenText:
			if inText {
				out.WriteString(token.text)
			}
		}
	}

	return out.String()
}

func endParagraph(out *strings.Builder, name string) {
	if name == "p" && !strings.HasSuffix(out.String(), "\n") {
		out.WriteByte('\n')
	}
}

func writeStartMarker(out *strings.Builder, name string) {
	switch name {
	case "tab":
		out.WriteByte('\t')
	case "br", "cr":
		out.WriteByte('\n')
	}
}

type tokenKind int

const (
	tokenStart tokenKind = iota
	tokenClose
	tokenText
)

type xmlToken struct {
	kind tokenKind
	name string
	text string
}

// tokenizeXML is a small tolerant tokenizer: it yields element starts, closing
// tags and text, and stops at the first malformed tag (as xmlparser errors do).
func tokenizeXML(xml string) []xmlToken {
	tokens := []xmlToken{}
	for pos := 0; pos < len(xml); {
		var more bool
		tokens, pos, more = appendToken(tokens, xml, pos)
		if !more {
			break
		}
	}

	return tokens
}

// appendToken reads the token at pos; more is false at a tag that never closes.
func appendToken(tokens []xmlToken, xml string, pos int) ([]xmlToken, int, bool) {
	if xml[pos] != '<' {
		run := textRun(xml[pos:])

		return append(tokens, xmlToken{kind: tokenText, text: run}), pos + len(run), true
	}
	token, end, ok := nextTag(xml, pos)
	if ok {
		tokens = append(tokens, token)
	}

	return tokens, end + 1, end >= 0
}

// textRun is the text up to the next tag.
func textRun(rest string) string {
	if next := strings.IndexByte(rest, '<'); next >= 0 {
		return rest[:next]
	}

	return rest
}

// nextTag reads the tag at pos; end is -1 when the tag is never closed.
func nextTag(xml string, pos int) (xmlToken, int, bool) {
	end := tagEnd(xml, pos)
	if end < 0 {
		return xmlToken{}, -1, false
	}
	token, ok := tagToken(xml[pos+1 : end])

	return token, end, ok
}

// tagEnd finds the closing '>' of the tag at pos, skipping quoted attribute values.
func tagEnd(xml string, pos int) int {
	var quote byte
	for i := pos + 1; i < len(xml); i++ {
		switch {
		case quote != 0:
			if xml[i] == quote {
				quote = 0
			}
		case xml[i] == '"' || xml[i] == '\'':
			quote = xml[i]
		case xml[i] == '>':
			return i
		}
	}

	return -1
}

func tagToken(inner string) (xmlToken, bool) {
	if inner == "" || inner[0] == '?' || inner[0] == '!' {
		return xmlToken{}, false
	}
	closing := inner[0] == '/'
	name := strings.TrimLeft(inner, "/")
	if cut := strings.IndexAny(name, " \t\r\n/"); cut >= 0 {
		name = name[:cut]
	}
	if colon := strings.IndexByte(name, ':'); colon >= 0 {
		name = name[colon+1:]
	}
	if closing {
		return xmlToken{kind: tokenClose, name: name}, true
	}

	return xmlToken{kind: tokenStart, name: name}, true
}
