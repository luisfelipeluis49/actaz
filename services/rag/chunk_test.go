package rag_test

import (
	"math"
	"strings"
	"testing"
	"unicode/utf8"

	"github.com/luisfelipeluis49/actaz/services/agents"
	"github.com/luisfelipeluis49/actaz/services/rag"
)

func TestChunkTextSplitsWithOverlapAndHandlesUnicode(t *testing.T) {
	t.Parallel()
	if got := rag.ChunkText("   olá mundo   "); len(got) != 1 || got[0] != "olá mundo" {
		t.Fatalf("short text: %v", got)
	}
	if got := rag.ChunkText("   \n\t  "); got == nil || len(got) != 0 {
		t.Fatalf("blank text must give an empty slice: %#v", got)
	}
	chunks := rag.ChunkText(strings.Repeat("ação ", 600))
	if len(chunks) < 2 {
		t.Fatalf("expected at least two chunks, got %d", len(chunks))
	}
	for _, chunk := range chunks {
		if utf8.RuneCountInString(chunk) > rag.ChunkMaxChars {
			t.Fatalf("chunk of %d characters", utf8.RuneCountInString(chunk))
		}
	}
}

func TestNormalizeL2ProducesUnitVectorAndRejectsZero(t *testing.T) {
	t.Parallel()
	for _, bad := range [][]float32{{0, 0}, {}} {
		if _, err := rag.NormalizeL2(bad); agents.KindOf(err) != agents.ErrInvalidEmbedding {
			t.Fatalf("%v must be an invalid embedding, got %v", bad, err)
		}
	}
	norm, err := rag.NormalizeL2([]float32{3, 4})
	if err != nil || math.Abs(float64(norm[0])-0.6) > 1e-5 || math.Abs(float64(norm[1])-0.8) > 1e-5 {
		t.Fatalf("normalised %v, %v", norm, err)
	}
}
