package rag_test

import (
	"bytes"
	"encoding/binary"
	"testing"

	"github.com/luisfelipeluis49/actaz/services/rag"
)

func extracted(t *testing.T, mime string, data []byte, want string, wantOK bool) {
	t.Helper()
	got, ok := rag.ExtractText(mime, data)
	if ok != wantOK || got != want {
		t.Fatalf("ExtractText(%q) = %q, %v; want %q, %v", mime, got, ok, want, wantOK)
	}
}

func TestExtractsPlainTextAndSkipsImages(t *testing.T) {
	t.Parallel()
	extracted(t, "text/plain", []byte("  Contrato social  "), "Contrato social", true)
	extracted(t, "image/png", []byte("\x89PNG\r\n\x1a\n"), "", false)
	extracted(t, "image/jpeg", []byte{0xff, 0xd8, 0xff}, "", false)
}

func TestExtractsUncompressedPDFTextAndSkipsImageOnlyPDF(t *testing.T) {
	t.Parallel()
	text := "%PDF-1.4\n1 0 obj\n<< /Length 44 >>\nstream\nBT /F1 12 Tf (Peticao inicial) Tj ET\nendstream\nendobj\n"
	extracted(t, "application/pdf", []byte(text), "Peticao inicial", true)
	scanned := "%PDF-1.4\n1 0 obj\n<< /Length 12 >>\nstream\n\x00\x01\x02\x03\nendstream\nendobj\n"
	extracted(t, "application/pdf", []byte(scanned), "", false)
}

type zipWriter struct{ bytes.Buffer }

func (z *zipWriter) u16(v uint16) { _ = binary.Write(&z.Buffer, binary.LittleEndian, v) }
func (z *zipWriter) u32(v uint32) { _ = binary.Write(&z.Buffer, binary.LittleEndian, v) }

// dataDescriptorDocx builds a stored entry whose local header has comp_size 0
// (flag bit 3) and a central directory that carries the true size.
func dataDescriptorDocx(xml, name []byte) []byte {
	size := uint32(len(xml))
	z := &zipWriter{}
	writeLocalHeader(z, name)
	z.Write(xml)
	z.WriteString("PK\x07\x08")
	z.u32(0)
	z.u32(size)
	z.u32(size)
	offset := uint32(z.Len())
	writeCentralHeader(z, name, size)
	writeEOCD(z, uint32(z.Len())-offset, offset)

	return z.Bytes()
}

func writeLocalHeader(z *zipWriter, name []byte) {
	z.WriteString("PK\x03\x04")
	z.u16(20)
	z.u16(0x0008)
	z.u16(0)
	for range 4 { // mod time/date, crc32, comp_size = 0, uncomp_size = 0
		z.u32(0)
	}
	z.u16(uint16(len(name)))
	z.u16(0)
	z.Write(name)
}

func writeCentralHeader(z *zipWriter, name []byte, size uint32) {
	z.WriteString("PK\x01\x02")
	z.u16(20)
	z.u16(20)
	z.u16(0x0008)
	z.u16(0)
	z.u32(0)
	z.u32(0)
	z.u32(size)
	z.u32(size)
	z.u16(uint16(len(name)))
	for range 4 {
		z.u16(0)
	}
	z.u32(0)
	z.u32(0)
	z.Write(name)
}

func writeEOCD(z *zipWriter, size, offset uint32) {
	z.WriteString("PK\x05\x06")
	z.u16(0)
	z.u16(0)
	z.u16(1)
	z.u16(1)
	z.u32(size)
	z.u32(offset)
	z.u16(0)
}

func TestExtractsDocxWithDataDescriptorViaCentralDirectory(t *testing.T) {
	t.Parallel()
	xml := []byte("<w:document><w:body><w:p><w:r><w:t>Clausula de eleicao de foro</w:t></w:r></w:p></w:body></w:document>")
	docx := dataDescriptorDocx(xml, []byte("word/document.xml"))
	mime := "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
	extracted(t, mime, docx, "Clausula de eleicao de foro", true)
}
