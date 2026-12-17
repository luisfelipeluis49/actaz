package rag

import (
	"bytes"
	"strings"
	"unicode/utf8"
)

const maxExtractedBytes = 16 * 1024 * 1024

const docxMime = "application/vnd.openxmlformats-officedocument.wordprocessingml.document"

// ExtractText extracts indexable plain text from supported document MIME types
// (text PDFs, DOCX and plain text). Scanned or image-only files return false
// so multimodal ingestion can handle them.
func ExtractText(mimeType string, data []byte) (string, bool) {
	var text string
	var ok bool
	switch strings.ToLower(strings.TrimSpace(mimeType)) {
	case "text/plain":
		text, ok = extractTxt(data)
	case docxMime:
		text, ok = extractDocx(data)
	case "application/pdf":
		text, ok = extractPDF(data)
	}
	trimmed := strings.TrimSpace(text)
	if !ok || trimmed == "" {
		return "", false
	}

	return trimmed, true
}

func extractTxt(data []byte) (string, bool) {
	if len(data) == 0 || len(data) > maxExtractedBytes {
		return "", false
	}

	return strings.ToValidUTF8(string(data), "�"), true
}

func findBytes(haystack, needle []byte) int { return bytes.Index(haystack, needle) }

func validUTF8(data []byte) bool { return utf8.Valid(data) }
