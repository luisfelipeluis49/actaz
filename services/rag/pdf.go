package rag

import (
	"bytes"
	"compress/zlib"
	"strings"
)

// extractPDF extracts the text operators (Tj / TJ) of uncompressed or FlateDecode streams.
func extractPDF(data []byte) (string, bool) {
	if !bytes.HasPrefix(data, []byte("%PDF-")) {
		return "", false
	}
	var out strings.Builder
	for pos := 0; out.Len() < maxExtractedBytes; {
		next, more := nextStream(&out, data, pos)
		if !more {
			break
		}
		pos = next
	}
	if strings.TrimSpace(out.String()) == "" {
		return "", false
	}

	return out.String(), true
}

// nextStream handles the first stream at or after pos and returns where to resume.
func nextStream(out *strings.Builder, data []byte, pos int) (int, bool) {
	rel := findBytes(data[pos:], []byte("stream"))
	if rel < 0 {
		return 0, false
	}
	keyword := pos + rel
	start, ok := streamStart(data, keyword+6)
	if !ok {
		return start, true
	}
	rel = findBytes(data[start:], []byte("endstream"))
	if rel < 0 {
		return 0, false
	}
	appendStream(out, data, keyword, start, start+rel)

	return start + rel + 9, true
}

// streamStart skips the end-of-line after the stream keyword; ok is false when there is no LF.
func streamStart(data []byte, at int) (int, bool) {
	if at < len(data) && data[at] == '\r' {
		at++
	}
	if at < len(data) && data[at] == '\n' {
		return at + 1, true
	}

	return at, false
}

func appendStream(out *strings.Builder, data []byte, keyword, start, end int) {
	stream := data[start:end]
	dictStart := max(keyword-256, 0)
	if findBytes(data[dictStart:keyword], []byte("/FlateDecode")) >= 0 {
		reader, err := zlib.NewReader(bytes.NewReader(stream))
		if err != nil {
			return
		}
		if inflated, ok := inflate(reader); ok {
			pdfTextOperators(inflated, out)
		}

		return
	}
	if len(stream) <= maxExtractedBytes {
		pdfTextOperators(stream, out)
	}
}

func isPDFSpace(b byte) bool { return b == ' ' || (b >= 9 && b <= 13) }

func isPDFDelim(data []byte, pos, size int) bool {
	before := pos == 0 || isPDFSpace(data[pos-1])
	after := pos+size >= len(data) || isPDFSpace(data[pos+size])

	return before && after
}

func pdfTextOperators(stream []byte, out *strings.Builder) {
	inText := false
	for i := 0; i < len(stream); {
		switch {
		case bytes.HasPrefix(stream[i:], []byte("BT")) && isPDFDelim(stream, i, 2):
			inText, i = true, i+2
		case bytes.HasPrefix(stream[i:], []byte("ET")) && isPDFDelim(stream, i, 2):
			inText, i = false, i+2
			endLine(out)
		case inText && stream[i] == '(':
			text, next := readPDFLiteral(stream, i+1)
			appendLiteral(out, text)
			i = next
		default:
			i++
		}
	}
}

func endLine(out *strings.Builder) {
	if out.Len() > 0 && !strings.HasSuffix(out.String(), "\n") {
		out.WriteByte('\n')
	}
}

func appendLiteral(out *strings.Builder, text string) {
	if text == "" {
		return
	}
	if current := out.String(); current != "" && !strings.HasSuffix(current, " ") &&
		!strings.HasSuffix(current, "\n") && !strings.HasSuffix(current, "\t") {
		out.WriteByte(' ')
	}
	out.WriteString(text)
}

var pdfEscapes = map[byte]byte{'n': '\n', 'r': '\r', 't': '\t'}

// readPDFLiteral reads a literal string with nested parentheses and escapes.
func readPDFLiteral(data []byte, i int) (string, int) {
	var out []byte
	for depth := 1; i < len(data) && depth > 0; {
		var step int
		out, depth, step = literalStep(out, data, i, depth)
		i += step
	}

	return strings.ToValidUTF8(string(out), "\uFFFD"), i
}

// literalStep consumes one token of a literal string and returns the new output, depth and bytes read.
func literalStep(out, data []byte, i, depth int) ([]byte, int, int) {
	switch ch := data[i]; {
	case ch == '\\' && i+1 < len(data):
		next := data[i+1]
		if mapped, ok := pdfEscapes[next]; ok {
			next = mapped
		}

		return append(out, next), depth, 2
	case ch == '(':
		return append(out, ch), depth + 1, 1
	case ch == ')' && depth > 1:
		return append(out, ch), depth - 1, 1
	case ch == ')':
		return out, depth - 1, 1
	default:
		return append(out, ch), depth, 1
	}
}
