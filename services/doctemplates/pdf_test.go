package doctemplates

import (
	"bytes"
	"strings"
	"testing"
)

func TestOutputIsAPdfWithXrefAndEof(t *testing.T) {
	t.Parallel()
	out := RenderPDF(LayoutPDFLines("Minuta", "Olá, mundo."))
	if !bytes.HasPrefix(out, []byte("%PDF-1.4")) {
		t.Fatal("expected %PDF-1.4 prefix")
	}
	if !bytes.HasSuffix(out, []byte("%%EOF\n")) {
		t.Fatal("expected EOF suffix")
	}
	if !bytes.Contains(out, []byte("xref")) {
		t.Fatal("expected xref table")
	}
}

func TestEscapesPdfDelimitersAndMapsLatinText(t *testing.T) {
	t.Parallel()
	if got := PDFString("a(b)c\\d"); got != `a\(b\)c\\d` {
		t.Fatalf("got %q", got)
	}
	if got := PDFString("ção €"); got != `\347\343o \200` {
		t.Fatalf("got %q", got)
	}
	if got := winAnsi('ã'); got != 0xE3 {
		t.Fatalf("got 0x%x", got)
	}
	if got := winAnsi('€'); got != 0x80 {
		t.Fatalf("got 0x%x", got)
	}
	if got := winAnsi('😀'); got != '?' {
		t.Fatalf("got 0x%x", got)
	}
}

func TestInjectedPdfSyntaxStaysLiteral(t *testing.T) {
	t.Parallel()
	lines := LayoutPDFLines("T", ") Tj (injected")
	stream := string(pageStream(lines[2:3]))
	if !strings.Contains(stream, `\) Tj \(injected`) {
		t.Fatalf("unexpected stream: %s", stream)
	}
}

func TestWrapsLongParagraphsAndPaginates(t *testing.T) {
	t.Parallel()
	body := strings.Repeat("palavra ", 2000)
	lines := LayoutPDFLines("Título", body)
	for _, l := range lines {
		if len([]rune(l.Text)) > pdfWrapColumns {
			t.Fatalf("line exceeded wrap columns: %q", l.Text)
		}
	}
	if len(paginatePDF(lines)) <= 1 {
		t.Fatal("expected multiple pages")
	}
}

func TestHardCutsOverlongWords(t *testing.T) {
	t.Parallel()
	lines := LayoutPDFLines("T", strings.Repeat("x", 300))
	for _, l := range lines {
		if len([]rune(l.Text)) > pdfWrapColumns {
			t.Fatalf("line exceeded wrap columns: %q", l.Text)
		}
	}
}
