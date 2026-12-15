package doctemplates

import (
	"bytes"
	"fmt"
	"strings"
	"unicode"
)

const (
	pdfPageWidth   = 595
	pdfPageHeight  = 842
	pdfMargin      = 72
	pdfFontSize    = 11
	pdfLeading     = 15
	pdfWrapColumns = 80
)

// PDFLine is one wrapped line of text in a generated PDF draft.
type PDFLine struct {
	Bold bool
	Text string
}

// LayoutPDFLines lays out title and body paragraphs as wrapped lines.
func LayoutPDFLines(title, body string) []PDFLine {
	var lines []PDFLine
	for _, raw := range wrapText(title, pdfWrapColumns) {
		lines = append(lines, PDFLine{Bold: true, Text: raw})
	}
	lines = append(lines, PDFLine{})
	for _, para := range strings.Split(body, "\n") {
		lines = appendParagraph(lines, para)
	}

	return lines
}

func appendParagraph(lines []PDFLine, para string) []PDFLine {
	if strings.TrimSpace(para) == "" {
		return append(lines, PDFLine{})
	}
	for _, raw := range wrapText(para, pdfWrapColumns) {
		lines = append(lines, PDFLine{Text: raw})
	}

	return lines
}

func wrapText(text string, columns int) []string {
	var out []string
	var current strings.Builder
	for _, word := range strings.Fields(text) {
		out = appendWrappedWord(out, &current, word, columns)
	}
	if current.Len() > 0 || len(out) == 0 {
		out = append(out, current.String())
	}

	return out
}

func appendWrappedWord(out []string, current *strings.Builder, word string, columns int) []string {
	runes := []rune(word)
	curLen := len([]rune(current.String()))
	if curLen > 0 && curLen+1+len(runes) > columns {
		out = append(out, current.String())
		current.Reset()
	}
	if current.Len() > 0 {
		current.WriteByte(' ')
	}
	if len(runes) > columns {
		return appendHardCutWord(out, current, runes, columns)
	}
	current.WriteString(word)

	return out
}

func appendHardCutWord(out []string, current *strings.Builder, runes []rune, columns int) []string {
	if current.Len() > 0 {
		out = append(out, current.String())
		current.Reset()
	}
	for start := 0; start < len(runes); start += columns {
		end := min(start+columns, len(runes))
		out = append(out, string(runes[start:end]))
	}

	return out
}

// RenderPDF renders lines to deterministic PDF 1.4 bytes.
func RenderPDF(lines []PDFLine) []byte {
	pages := paginatePDF(lines)
	objects := buildPDFObjects(pages)

	var out bytes.Buffer
	out.WriteString("%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
	offsets := writePDFObjects(&out, objects)
	writePDFTrailer(&out, offsets)

	return out.Bytes()
}

func buildPDFObjects(pages [][]PDFLine) [][]byte {
	pageCount := len(pages)
	objects := make([][]byte, 0, 4+pageCount*2)
	kids := make([]string, 0, pageCount)
	for i := range pageCount {
		kids = append(kids, fmt.Sprintf("%d 0 R", 5+i*2))
	}
	objects = append(objects, []byte("<< /Type /Catalog /Pages 2 0 R >>"))
	objects = append(objects, fmt.Appendf(nil, "<< /Type /Pages /Kids [%s] /Count %d >>", strings.Join(kids, " "), pageCount))
	objects = append(objects, []byte("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"))
	objects = append(objects, []byte("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"))
	for i, page := range pages {
		objects = appendPageObjects(objects, i, page)
	}

	return objects
}

func appendPageObjects(objects [][]byte, index int, page []PDFLine) [][]byte {
	contentID := 6 + index*2
	pageObj := fmt.Appendf(nil,
		"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents %d 0 R >>",
		pdfPageWidth, pdfPageHeight, contentID,
	)
	stream := pageStream(page)
	var contentObj bytes.Buffer
	fmt.Fprintf(&contentObj, "<< /Length %d >>\nstream\n", len(stream))
	contentObj.Write(stream)
	contentObj.WriteString("\nendstream")

	return append(objects, pageObj, contentObj.Bytes())
}

func writePDFObjects(out *bytes.Buffer, objects [][]byte) []int {
	offsets := make([]int, len(objects))
	for i, body := range objects {
		offsets[i] = out.Len()
		fmt.Fprintf(out, "%d 0 obj\n", i+1)
		out.Write(body)
		out.WriteString("\nendobj\n")
	}

	return offsets
}

func writePDFTrailer(out *bytes.Buffer, offsets []int) {
	xrefAt := out.Len()
	fmt.Fprintf(out, "xref\n0 %d\n0000000000 65535 f \n", len(offsets)+1)
	for _, offset := range offsets {
		fmt.Fprintf(out, "%010d 00000 n \n", offset)
	}
	fmt.Fprintf(out, "trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n", len(offsets)+1, xrefAt)
}

func paginatePDF(lines []PDFLine) [][]PDFLine {
	perPage := max((pdfPageHeight-2*pdfMargin)/pdfLeading, 1)
	if len(lines) == 0 {
		return [][]PDFLine{{}}
	}
	var pages [][]PDFLine
	for start := 0; start < len(lines); start += perPage {
		end := min(start+perPage, len(lines))
		pages = append(pages, lines[start:end])
	}

	return pages
}

func pageStream(lines []PDFLine) []byte {
	var stream strings.Builder
	y := pdfPageHeight - pdfMargin
	for _, line := range lines {
		font := "F1"
		if line.Bold {
			font = "F2"
		}
		fmt.Fprintf(&stream, "BT /%s %d Tf 1 0 0 1 %d %d Tm (%s) Tj ET\n", font, pdfFontSize, pdfMargin, y, PDFString(line.Text))
		y -= pdfLeading
	}

	return []byte(stream.String())
}

// PDFString encodes text as a WinAnsi PDF literal string body, escaping delimiters.
func PDFString(text string) string {
	var out strings.Builder
	out.Grow(len(text))
	for _, c := range text {
		writePDFByte(&out, winAnsi(c))
	}

	return out.String()
}

func writePDFByte(out *strings.Builder, b byte) {
	switch {
	case b == '(' || b == ')' || b == '\\':
		out.WriteByte('\\')
		out.WriteByte(b)
	case b >= 0x20 && b <= 0x7E:
		out.WriteByte(b)
	default:
		fmt.Fprintf(out, "\\%03o", b)
	}
}

var winAnsiSpecials = map[rune]byte{
	'\u20AC': 0x80, '\u201A': 0x82, '\u0192': 0x83, '\u201E': 0x84,
	'\u2026': 0x85, '\u2020': 0x86, '\u2021': 0x87, '\u02C6': 0x88,
	'\u2030': 0x89, '\u0160': 0x8A, '\u2039': 0x8B, '\u0152': 0x8C,
	'\u017D': 0x8E, '\u2018': 0x91, '\u2019': 0x92, '\u201C': 0x93,
	'\u201D': 0x94, '\u2022': 0x95, '\u2013': 0x96, '\u2014': 0x97,
	'\u02DC': 0x98, '\u2122': 0x99, '\u0161': 0x9A, '\u203A': 0x9B,
	'\u0153': 0x9C, '\u017E': 0x9E, '\u0178': 0x9F,
}

func winAnsi(c rune) byte {
	if b, ok := winAnsiSpecials[c]; ok {
		return b
	}
	if c < 0x80 {
		if unicode.IsControl(c) {
			return ' '
		}
		return byte(c)
	}
	if c >= 0xA0 && c <= 0xFF {
		return byte(c)
	}

	return '?'
}
