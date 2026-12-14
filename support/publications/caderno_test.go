package publications

import (
	"bytes"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"io"
	"slices"
	"testing"
)

func syntheticPage(from, to int) map[string]any {
	items := make([]map[string]any, 0, to-from)
	for id := from; id < to; id++ {
		items = append(items, map[string]any{"id": id, "texto": "sintético"})
	}

	return map[string]any{"count": len(items), "items": items}
}

func TestScansEveryItemOfEveryPageAndHashesTheWholeFile(t *testing.T) {
	zipBytes := BuildTestZip([]TestZipPage{
		{Name: "X-D-2026-12-02_1.json", Page: syntheticPage(0, 3)},
		{Name: "X-D-2026-12-02_2.json", Page: syntheticPage(3, 5)},
	})
	var ids []int64
	stats, err := ScanCaderno(bytes.NewReader(zipBytes), func(item map[string]any) {
		n, _ := item["id"].(interface{ Int64() (int64, error) }).Int64()
		ids = append(ids, n)
	})
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(zipBytes)
	if !slices.Equal(ids, []int64{0, 1, 2, 3, 4}) || stats.Entries != 2 || stats.Items != 5 ||
		stats.Bytes != uint64(len(zipBytes)) || stats.SHA256 != hex.EncodeToString(sum[:]) {
		t.Fatalf("ids=%v stats=%+v", ids, stats)
	}
}

type oneByteReader struct{ data []byte }

func (r *oneByteReader) Read(p []byte) (int, error) {
	if len(r.data) == 0 {
		return 0, io.EOF
	}
	if len(p) == 0 {
		return 0, nil
	}
	p[0] = r.data[0]
	r.data = r.data[1:]

	return 1, nil
}

func TestReadsByteByByteStreams(t *testing.T) {
	zipBytes := BuildTestZip([]TestZipPage{{Name: "X-D-2026-12-02_1.json", Page: syntheticPage(0, 2)}})
	stats, err := ScanCaderno(&oneByteReader{data: zipBytes}, nil)
	if err != nil {
		t.Fatal(err)
	}
	sum := sha256.Sum256(zipBytes)
	if stats.Items != 2 || stats.SHA256 != hex.EncodeToString(sum[:]) {
		t.Fatalf("stats=%+v", stats)
	}
}

func TestRefusesWhatItCannotStreamSafely(t *testing.T) {
	if _, err := ScanCaderno(bytes.NewReader([]byte("not a zip at all")), nil); !errors.Is(err, ErrCadernoNotAZip) {
		t.Fatalf("not a zip = %v", err)
	}
	if _, err := ScanCaderno(bytes.NewReader(nil), nil); !errors.Is(err, ErrCadernoNotAZip) {
		t.Fatalf("empty = %v", err)
	}
	withDescriptor := BuildTestZip([]TestZipPage{{Name: "a.json", Page: syntheticPage(0, 1)}})
	withDescriptor[6] |= 0x08
	if _, err := ScanCaderno(bytes.NewReader(withDescriptor), nil); !errors.Is(err, ErrCadernoDataDescriptor) {
		t.Fatalf("descriptor = %v", err)
	}
	wantRefusesZip64AndTruncated(t)
}

func wantRefusesZip64AndTruncated(t *testing.T) {
	t.Helper()

	huge := BuildTestZip([]TestZipPage{{Name: "a.json", Page: syntheticPage(0, 1)}})
	copy(huge[22:26], []byte{0xff, 0xff, 0xff, 0xff})
	if _, err := ScanCaderno(bytes.NewReader(huge), nil); !errors.Is(err, ErrCadernoZip64) {
		t.Fatalf("zip64 = %v", err)
	}
	truncated := BuildTestZip([]TestZipPage{{Name: "a.json", Page: syntheticPage(0, 50)}})
	if _, err := ScanCaderno(bytes.NewReader(truncated[:60]), nil); err == nil {
		t.Fatal("truncated zip must fail")
	}
}

func TestParsesMetadataWithAndWithoutAFile(t *testing.T) {
	full := ParseCadernoMeta([]byte(`{
		"status": "Processado", "versao": 2, "total_comunicacoes": 3041, "numero_paginas": 4,
		"tamanho_bytes": 2671046, "hash": "C5AA2A8240346F62D307AFDEF08829E7F3DD9CD7E151A376EA5305F12834D9AC",
		"url": "https://example.invalid/caderno.zip"
	}`))
	if !full.HasFile() || full.Version != 2 || full.SizeBytes == nil || *full.SizeBytes != 2671046 ||
		full.SHA256 == nil || *full.SHA256 != "c5aa2a8240346f62d307afdef08829e7f3dd9cd7e151a376ea5305f12834d9ac" {
		t.Fatalf("full = %+v", full)
	}
	empty := ParseCadernoMeta([]byte(`{"status": "Sem comunicações", "versao": 1, "total_comunicacoes": 0, "tamanho_bytes": "", "hash": "", "url": ""}`))
	if empty.HasFile() || empty.SizeBytes != nil || empty.SHA256 != nil {
		t.Fatalf("empty = %+v", empty)
	}
}
