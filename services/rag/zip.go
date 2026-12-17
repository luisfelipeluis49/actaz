package rag

import (
	"bytes"
	"compress/flate"
	"encoding/binary"
	"io"
)

func le16(b []byte, i int) int { return int(binary.LittleEndian.Uint16(b[i:])) }

func le32(b []byte, i int) int { return int(binary.LittleEndian.Uint32(b[i:])) }

// readZipEntry prefers the central directory so data-descriptor entries (Word,
// LibreOffice, Google Docs, local comp_size 0) work, then scans local headers.
func readZipEntry(data, target []byte) ([]byte, bool) {
	if entry, ok := readFromCentralDir(data, target); ok {
		return entry, true
	}

	return readFromLocalHeaders(data, target)
}

func readFromLocalHeaders(data, target []byte) ([]byte, bool) {
	for pos := 0; pos+30 <= len(data) && bytes.Equal(data[pos:pos+4], []byte("PK\x03\x04")); {
		method, compSize := le16(data, pos+8), le32(data, pos+18)
		nameLen, extraLen := le16(data, pos+26), le16(data, pos+28)
		dataStart := pos + 30 + nameLen + extraLen
		dataEnd := dataStart + compSize
		if dataStart > len(data) || dataEnd > len(data) {
			return nil, false
		}
		if bytes.Equal(data[pos+30:pos+30+nameLen], target) {
			return decompress(method, data[dataStart:dataEnd])
		}
		pos = dataEnd
	}

	return nil, false
}

func findEOCD(data []byte) (int, bool) {
	if len(data) < 22 {
		return 0, false
	}
	from := max(len(data)-65557, 0)
	rel := bytes.LastIndex(data[from:], []byte("PK\x05\x06"))
	if rel < 0 || from+rel+22 > len(data) {
		return 0, false
	}

	return from + rel, true
}

func readFromCentralDir(data, target []byte) ([]byte, bool) {
	eocd, ok := findEOCD(data)
	if !ok {
		return nil, false
	}
	offset := le32(data, eocd+16)
	end := offset + le32(data, eocd+12)
	if end > eocd {
		return nil, false
	}

	return scanCentralDir(data, target, offset, end)
}

func scanCentralDir(data, target []byte, pos, end int) ([]byte, bool) {
	for pos+46 <= end && bytes.Equal(data[pos:pos+4], []byte("PK\x01\x02")) {
		next := pos + 46 + le16(data, pos+28) + le16(data, pos+30) + le16(data, pos+32)
		if next > end {
			return nil, false
		}
		if centralNameIs(data, pos, target) {
			return entryFromCentral(data, pos)
		}
		pos = next
	}

	return nil, false
}

func centralNameIs(data []byte, pos int, target []byte) bool {
	return bytes.Equal(data[pos+46:pos+46+le16(data, pos+28)], target)
}

// entryFromCentral reads the entry named by the central header at pos through its local header.
func entryFromCentral(data []byte, pos int) ([]byte, bool) {
	method, compSize, local := le16(data, pos+10), le32(data, pos+20), le32(data, pos+42)
	if local+30 > len(data) || !bytes.Equal(data[local:local+4], []byte("PK\x03\x04")) {
		return nil, false
	}
	start := local + 30 + le16(data, local+26) + le16(data, local+28)
	if start+compSize > len(data) {
		return nil, false
	}

	return decompress(method, data[start:start+compSize])
}

func decompress(method int, compressed []byte) ([]byte, bool) {
	switch method {
	case 0:
		return append([]byte{}, compressed...), len(compressed) <= maxExtractedBytes
	case 8:
		return inflate(flate.NewReader(bytes.NewReader(compressed)))
	}

	return nil, false
}

// inflate reads at most maxExtractedBytes+1 bytes and rejects anything larger.
func inflate(reader io.ReadCloser) ([]byte, bool) {
	defer func() { _ = reader.Close() }()
	out, err := io.ReadAll(io.LimitReader(reader, maxExtractedBytes+1))
	if err != nil || len(out) > maxExtractedBytes {
		return nil, false
	}

	return out, true
}
