// Package vault provides private, firm-scoped encrypted document storage
// (Cofre) and filing-proof migration/erasure parity with the Rust oracle.
package vault

import (
	"bytes"
	"fmt"
	"strings"
	"unicode/utf8"
)

// Disk names and size caps matching src/config/filesystems.rs and src/services/vault.rs.
const (
	DiskName           = "vault"
	FilingProofsDisk   = "filing_proofs"
	MaxDocumentBytes   = 10 * 1024 * 1024
	MaxCiphertextBytes = 32 * 1024 * 1024
)

// SniffMime detects PDF, JPEG or PNG from magic bytes, ignoring client headers.
func SniffMime(data []byte) string {
	switch {
	case bytes.HasPrefix(data, []byte("%PDF-")):
		return "application/pdf"
	case len(data) >= 3 && data[0] == 0xff && data[1] == 0xd8 && data[2] == 0xff:
		return "image/jpeg"
	case bytes.HasPrefix(data, []byte("\x89PNG\r\n\x1a\n")):
		return "image/png"
	default:
		return ""
	}
}

// SniffMultimodalMime detects multimodal attachment types from magic bytes.
// declaredMime only disambiguates shared container formats after magic-byte verification.
func SniffMultimodalMime(data []byte, declaredMime string) string {
	if mime := SniffMime(data); mime != "" {
		return mime
	}
	declared := normalizeDeclaredMime(declaredMime)
	if mime := sniffRiffAndStream(data, declared); mime != "" {
		return mime
	}
	if mime := sniffISOBMFF(data, declared); mime != "" {
		return mime
	}

	return sniffWebM(data, declared)
}

func normalizeDeclaredMime(raw string) string {
	base, _, _ := strings.Cut(raw, ";")

	return strings.ToLower(strings.TrimSpace(base))
}

func sniffRiffAndStream(data []byte, declared string) string {
	switch {
	case len(data) >= 12 && bytes.Equal(data[0:4], []byte("RIFF")) && bytes.Equal(data[8:12], []byte("WEBP")):
		return "image/webp"
	case len(data) >= 12 && bytes.Equal(data[0:4], []byte("RIFF")) && bytes.Equal(data[8:12], []byte("WAVE")):
		return "audio/wav"
	case bytes.HasPrefix(data, []byte("OggS")):
		return "audio/ogg"
	case bytes.HasPrefix(data, []byte("ID3")) || (len(data) >= 2 && data[0] == 0xff && (data[1]&0xe0) == 0xe0):
		return pickDeclared(declared, "audio/mp3", "audio/mpeg")
	default:
		return ""
	}
}

func sniffISOBMFF(data []byte, declared string) string {
	if len(data) < 12 || !bytes.Equal(data[4:8], []byte("ftyp")) {
		return ""
	}
	switch string(data[8:12]) {
	case "heic", "heix", "heim", "heis":
		return "image/heic"
	case "mif1", "msf1":
		return pickDeclared(declared, "image/heif", "image/heic")
	case "M4A ":
		return "audio/m4a"
	case "mp41", "mp42", "isom", "avc1":
		return pickDeclared(declared, "audio/m4a", "video/mp4")
	default:
		return ""
	}
}

func sniffWebM(data []byte, declared string) string {
	if !bytes.HasPrefix(data, []byte{0x1a, 0x45, 0xdf, 0xa3}) {
		return ""
	}
	header := data[:min(len(data), 64)]
	if bytes.Contains(header, []byte("webm")) {
		return pickDeclared(declared, "video/webm", "audio/webm")
	}

	return ""
}

func pickDeclared(declared, match, fallback string) string {
	if declared == match {
		return match
	}

	return fallback
}

// ValidStoredMime checks that decrypted bytes match the stored MIME type.
func ValidStoredMime(data []byte, mimeType string) bool {
	switch mimeType {
	case "text/plain":
		return utf8.Valid(data)
	case "application/zip":
		return bytes.HasPrefix(data, []byte("PK\x03\x04")) || bytes.HasPrefix(data, []byte("PK\x05\x06"))
	default:
		return SniffMultimodalMime(data, mimeType) == mimeType
	}
}

var mimeExtensions = map[string]string{
	"application/pdf": "pdf",
	"image/jpeg":      "jpg",
	"image/png":       "png",
	"image/webp":      "webp",
	"image/heic":      "heic",
	"image/heif":      "heif",
	"audio/wav":       "wav",
	"audio/ogg":       "ogg",
	"audio/mp3":       "mp3",
	"audio/mpeg":      "mp3",
	"audio/m4a":       "m4a",
	"audio/webm":      "webm",
	"video/webm":      "webm",
	"video/mp4":       "mp4",
	"text/plain":      "txt",
}

// DownloadExtension maps a MIME type to a safe extension for Content-Disposition.
func DownloadExtension(mimeType string) string {
	if ext, ok := mimeExtensions[mimeType]; ok {
		return ext
	}

	return "bin"
}

// DownloadName builds the neutral download filename for a Vault document.
func DownloadName(id int64, mimeType string) string {
	return fmt.Sprintf("documento-%d.%s", id, DownloadExtension(mimeType))
}
