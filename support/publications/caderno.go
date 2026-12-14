package publications

import (
	"bytes"
	"compress/flate"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"hash"
	"io"
	"strconv"
	"strings"
)

const (
	// MaxEntryBytes is the largest uncompressed entry accepted (a page is ~5 MB).
	MaxEntryBytes = 64 * 1024 * 1024
	// MaxDownloadBytes is the largest download accepted (~130 MB for TJSP).
	MaxDownloadBytes = 1024 * 1024 * 1024

	zipLocalHeader      uint32 = 0x04034b50
	zipCentralDirectory uint32 = 0x02014b50
	zipEndOfCentral     uint32 = 0x06054b50
	zipDataDescriptor   uint16 = 0x0008
	zipMethodStored     uint16 = 0
	zipMethodDeflate    uint16 = 8
)

// CadernoMeta is the metadata returned by GET /api/v1/caderno/{sigla}/{date}/D.
type CadernoMeta struct {
	Status    string
	Version   int
	Total     uint64
	SizeBytes *uint64
	SHA256    *string
	// URL is presigned and short-lived; never log or store it.
	URL *string
}

// ParseCadernoMeta parses the caderno metadata defensively.
func ParseCadernoMeta(body []byte) CadernoMeta {
	var raw map[string]any
	decoder := json.NewDecoder(bytes.NewReader(body))
	decoder.UseNumber()
	if err := decoder.Decode(&raw); err != nil {
		return CadernoMeta{}
	}

	return metaFromMap(raw)
}

func metaFromMap(raw map[string]any) CadernoMeta {
	version, _ := metaUint(raw["versao"])
	total, _ := metaUint(raw["total_comunicacoes"])
	size, hasSize := metaUint(raw["tamanho_bytes"])
	var sizePtr *uint64
	if hasSize {
		sizePtr = &size
	}

	return CadernoMeta{
		Status: str(metaText(raw["status"])), Version: int(version), Total: total,
		SizeBytes: sizePtr, SHA256: parseHex64(metaText(raw["hash"])), URL: metaText(raw["url"]),
	}
}

func metaText(v any) *string {
	s, ok := v.(string)
	if !ok {
		return nil
	}
	if t := strings.TrimSpace(s); t != "" {
		return &t
	}

	return nil
}

func metaUint(v any) (uint64, bool) {
	switch n := v.(type) {
	case json.Number:
		u, err := strconv.ParseUint(n.String(), 10, 64)
		return u, err == nil
	case string:
		u, err := strconv.ParseUint(strings.TrimSpace(n), 10, 64)
		return u, err == nil
	default:
		return 0, false
	}
}

func parseHex64(s *string) *string {
	if s == nil || len(*s) != 64 {
		return nil
	}
	lower := strings.ToLower(*s)
	if _, err := hex.DecodeString(lower); err != nil {
		return nil
	}

	return &lower
}

// HasFile reports whether the metadata points to a downloadable caderno ZIP.
func (m CadernoMeta) HasFile() bool { return m.Total > 0 && m.URL != nil && m.SHA256 != nil }

// CadernoError is a fixed scan failure reason with no item text or names.
type CadernoError string

const (
	ErrCadernoIO                     CadernoError = "read failed"
	ErrCadernoNotAZip                CadernoError = "not a ZIP file"
	ErrCadernoDataDescriptor         CadernoError = "ZIP data descriptors are not supported"
	ErrCadernoZip64                  CadernoError = "ZIP64 is not supported"
	ErrCadernoUnsupportedCompression CadernoError = "unsupported compression method"
	ErrCadernoEntryTooLarge          CadernoError = "entry larger than the limit"
	ErrCadernoDownloadTooLarge       CadernoError = "download larger than the limit"
	ErrCadernoInvalidJSON            CadernoError = "invalid JSON page"
)

func (e CadernoError) Error() string { return string(e) }

// ScanStats summarizes a completed caderno ZIP scan.
type ScanStats struct {
	Entries uint32
	Items   uint64
	Bytes   uint64
	SHA256  string
}

type hashingReader struct {
	inner     io.Reader
	hasher    hash.Hash
	bytes     uint64
	limit     uint64
	overLimit bool
}

func (h *hashingReader) Read(p []byte) (int, error) {
	n, err := h.inner.Read(p)
	if n > 0 {
		h.bytes += uint64(n)
		if h.bytes > h.limit {
			h.overLimit = true
			return 0, ErrCadernoDownloadTooLarge
		}
		_, _ = h.hasher.Write(p[:n])
	}

	return n, err
}

func (h *hashingReader) errorOr(err error) error {
	if h.overLimit {
		return ErrCadernoDownloadTooLarge
	}

	return err
}

// ScanCaderno reads a caderno ZIP sequentially from r, hashing every byte and
// calling onItem for every item on every JSON page.
func ScanCaderno(r io.Reader, onItem func(map[string]any)) (ScanStats, error) {
	in := &hashingReader{inner: r, hasher: sha256.New(), limit: MaxDownloadBytes}
	var stats ScanStats
	if err := scanEntries(in, onItem, &stats); err != nil {
		return stats, in.errorOr(err)
	}
	if _, err := io.Copy(io.Discard, in); err != nil {
		return stats, in.errorOr(ErrCadernoIO)
	}
	stats.Bytes = in.bytes
	stats.SHA256 = hex.EncodeToString(in.hasher.Sum(nil))

	return stats, nil
}

func scanEntries(in *hashingReader, onItem func(map[string]any), stats *ScanStats) error {
	for {
		sig, err := readUint32LE(in)
		if err != nil {
			return signatureError(err, stats.Entries)
		}
		if sig != zipLocalHeader {
			return endOfEntriesError(sig, stats.Entries)
		}
		if err := readZipEntry(in, onItem, stats); err != nil {
			return err
		}
		stats.Entries++
	}
}

func endOfEntriesError(sig uint32, entries uint32) error {
	if (sig == zipCentralDirectory || sig == zipEndOfCentral) && entries > 0 {
		return nil
	}

	return ErrCadernoNotAZip
}

func signatureError(err error, entries uint32) error {
	if entries == 0 && (errors.Is(err, io.EOF) || errors.Is(err, io.ErrUnexpectedEOF)) {
		return ErrCadernoNotAZip
	}

	return ErrCadernoIO
}

type localHeader struct {
	flags, method            uint16
	compressed, uncompressed uint32
	nameLen, extraLen        uint16
}

func readLocalHeader(in io.Reader) (localHeader, error) {
	var raw [26]byte
	if _, err := io.ReadFull(in, raw[:]); err != nil {
		return localHeader{}, ErrCadernoIO
	}
	h := localHeader{
		flags: binary.LittleEndian.Uint16(raw[2:4]), method: binary.LittleEndian.Uint16(raw[4:6]),
		compressed: binary.LittleEndian.Uint32(raw[14:18]), uncompressed: binary.LittleEndian.Uint32(raw[18:22]),
		nameLen: binary.LittleEndian.Uint16(raw[22:24]), extraLen: binary.LittleEndian.Uint16(raw[24:26]),
	}

	return h, validateLocalHeader(h)
}

func validateLocalHeader(h localHeader) error {
	if h.flags&zipDataDescriptor != 0 {
		return ErrCadernoDataDescriptor
	}
	if h.compressed == ^uint32(0) || h.uncompressed == ^uint32(0) {
		return ErrCadernoZip64
	}
	if uint64(h.uncompressed) > MaxEntryBytes {
		return ErrCadernoEntryTooLarge
	}

	return nil
}

func readZipEntry(in io.Reader, onItem func(map[string]any), stats *ScanStats) error {
	h, err := readLocalHeader(in)
	if err != nil {
		return err
	}
	name := make([]byte, h.nameLen)
	if _, err := io.ReadFull(in, name); err != nil {
		return ErrCadernoIO
	}
	if _, err := io.CopyN(io.Discard, in, int64(h.extraLen)); err != nil {
		return ErrCadernoIO
	}

	return processEntryBody(io.LimitReader(in, int64(h.compressed)), name, h.method, onItem, stats)
}

func processEntryBody(body io.Reader, name []byte, method uint16, onItem func(map[string]any), stats *ScanStats) error {
	if !bytes.HasSuffix(name, []byte(".json")) {
		_, err := io.Copy(io.Discard, body)
		return ioOrNil(err)
	}
	page, err := inflateEntry(body, method)
	if err != nil {
		return err
	}
	if _, err := io.Copy(io.Discard, body); err != nil {
		return ErrCadernoIO
	}

	return emitPageItems(page, onItem, stats)
}

func ioOrNil(err error) error {
	if err != nil {
		return ErrCadernoIO
	}

	return nil
}

func inflateEntry(body io.Reader, method uint16) ([]byte, error) {
	r, cleanup, err := entryReader(body, method)
	if err != nil {
		return nil, err
	}
	defer cleanup()
	page, err := io.ReadAll(io.LimitReader(r, MaxEntryBytes+1))
	if err != nil {
		return nil, ErrCadernoIO
	}
	if uint64(len(page)) > MaxEntryBytes {
		return nil, ErrCadernoEntryTooLarge
	}

	return page, nil
}

func entryReader(body io.Reader, method uint16) (io.Reader, func(), error) {
	switch method {
	case zipMethodDeflate:
		fr := flate.NewReader(body)
		return fr, func() { _ = fr.Close() }, nil
	case zipMethodStored:
		return body, func() {}, nil
	default:
		return nil, nil, ErrCadernoUnsupportedCompression
	}
}

func emitPageItems(page []byte, onItem func(map[string]any), stats *ScanStats) error {
	items, err := DecodeItems(page)
	if err != nil {
		return ErrCadernoInvalidJSON
	}
	for _, item := range items {
		stats.Items++
		if onItem != nil {
			onItem(item)
		}
	}

	return nil
}

func readUint32LE(r io.Reader) (uint32, error) {
	var b [4]byte
	if _, err := io.ReadFull(r, b[:]); err != nil {
		return 0, err
	}

	return binary.LittleEndian.Uint32(b[:]), nil
}

// TestZipPage is one JSON entry for BuildTestZip.
type TestZipPage struct {
	Name string
	Page map[string]any
}

// BuildTestZip builds a deflated caderno ZIP in memory for tests and fakes.
func BuildTestZip(pages []TestZipPage) []byte {
	var zipBuf, central bytes.Buffer
	for _, p := range pages {
		writeTestZipEntry(&zipBuf, &central, p)
	}
	centralOffset, centralLen := uint32(zipBuf.Len()), uint32(central.Len())
	zipBuf.Write(central.Bytes())
	writeEndOfCentral(&zipBuf, uint16(len(pages)), centralLen, centralOffset)

	return zipBuf.Bytes()
}

func writeTestZipEntry(zipBuf, central *bytes.Buffer, p TestZipPage) {
	raw, _ := json.Marshal(p.Page)
	comp := deflateBytes(raw)
	offset := uint32(zipBuf.Len())
	hdr := entryHeaderBytes(uint32(len(comp)), uint32(len(raw)), uint16(len(p.Name)))
	_ = binary.Write(zipBuf, binary.LittleEndian, zipLocalHeader)
	zipBuf.Write(hdr)
	zipBuf.WriteString(p.Name)
	zipBuf.Write(comp)
	appendCentralEntry(central, hdr, offset, p.Name)
}

func deflateBytes(raw []byte) []byte {
	var out bytes.Buffer
	fw, _ := flate.NewWriter(&out, flate.DefaultCompression)
	_, _ = fw.Write(raw)
	_ = fw.Close()

	return out.Bytes()
}

func entryHeaderBytes(compLen, rawLen uint32, nameLen uint16) []byte {
	var b bytes.Buffer
	_ = binary.Write(&b, binary.LittleEndian, uint16(20))
	_ = binary.Write(&b, binary.LittleEndian, uint16(2))
	_ = binary.Write(&b, binary.LittleEndian, zipMethodDeflate)
	b.Write([]byte{0, 0, 0, 0})
	_ = binary.Write(&b, binary.LittleEndian, uint32(0))
	_ = binary.Write(&b, binary.LittleEndian, compLen)
	_ = binary.Write(&b, binary.LittleEndian, rawLen)
	_ = binary.Write(&b, binary.LittleEndian, nameLen)
	_ = binary.Write(&b, binary.LittleEndian, uint16(0))

	return b.Bytes()
}

func appendCentralEntry(central *bytes.Buffer, hdr []byte, offset uint32, name string) {
	_ = binary.Write(central, binary.LittleEndian, zipCentralDirectory)
	_ = binary.Write(central, binary.LittleEndian, uint16(20))
	central.Write(hdr)
	central.Write([]byte{0, 0, 0, 0, 0, 0})
	_ = binary.Write(central, binary.LittleEndian, uint32(0))
	_ = binary.Write(central, binary.LittleEndian, offset)
	central.WriteString(name)
}

func writeEndOfCentral(zipBuf *bytes.Buffer, count uint16, centralLen, centralOffset uint32) {
	_ = binary.Write(zipBuf, binary.LittleEndian, zipEndOfCentral)
	zipBuf.Write([]byte{0, 0, 0, 0})
	_ = binary.Write(zipBuf, binary.LittleEndian, count)
	_ = binary.Write(zipBuf, binary.LittleEndian, count)
	_ = binary.Write(zipBuf, binary.LittleEndian, centralLen)
	_ = binary.Write(zipBuf, binary.LittleEndian, centralOffset)
	_ = binary.Write(zipBuf, binary.LittleEndian, uint16(0))
}
