// Package rag holds the pure parts of the retrieval-augmented memory: text
// chunking, vector normalisation and document text extraction.
package rag

import (
	"crypto/sha256"
	"encoding/hex"
	"math"
	"strconv"
	"strings"
	"unicode"

	"github.com/luisfelipeluis49/actaz/services/agents"
)

const (
	// ChunkMaxChars is the maximum characters per chunk (~300 Portuguese tokens, below the embedding model limit).
	ChunkMaxChars = 1200
	// ChunkOverlapChars is the overlap between consecutive chunks to keep context across boundaries.
	ChunkOverlapChars = 200
)

// ChunkText splits text into overlapping chunks, preferring whitespace boundaries.
func ChunkText(raw string) []string {
	trimmed := strings.TrimSpace(strings.ReplaceAll(raw, "\r\n", "\n"))
	if trimmed == "" {
		return []string{}
	}
	runes := []rune(trimmed)
	if len(runes) <= ChunkMaxChars {
		return []string{trimmed}
	}

	return splitRunes(runes)
}

func splitRunes(runes []rune) []string {
	chunks := []string{}
	for start := 0; start < len(runes); {
		end := chunkEnd(runes, start)
		if slice := strings.TrimSpace(string(runes[start:end])); slice != "" {
			chunks = append(chunks, slice)
		}
		if end >= len(runes) {
			break
		}
		start = nextStart(runes, start, end)
	}

	return chunks
}

// chunkEnd breaks on whitespace within the second half of the window when it can.
func chunkEnd(runes []rune, start int) int {
	end := min(start+ChunkMaxChars, len(runes))
	if end >= len(runes) {
		return end
	}
	for i := end - 1; i >= start+ChunkMaxChars/2; i-- {
		if unicode.IsSpace(runes[i]) {
			return i
		}
	}

	return end
}

func nextStart(runes []rune, start, end int) int {
	next := max(end-ChunkOverlapChars, 0)
	if next <= start {
		next = end
	}
	for next < len(runes) && unicode.IsSpace(runes[next]) {
		next++
	}

	return next
}

// ContentSHA256 is the lowercase SHA-256 hex digest used for idempotent indexing.
func ContentSHA256(text string) string {
	sum := sha256.Sum256([]byte(text))

	return hex.EncodeToString(sum[:])
}

// NormalizeL2 scales a vector to unit length so cosine distance and inner
// product agree across truncated widths.
func NormalizeL2(values []float32) ([]float32, error) {
	if len(values) == 0 {
		return nil, agents.New(agents.ErrInvalidEmbedding)
	}
	norm, ok := l2Norm(values)
	if !ok {
		return nil, agents.New(agents.ErrInvalidEmbedding)
	}
	out := make([]float32, len(values))
	for i, v := range values {
		out[i] = float32(float64(v) / norm)
	}

	return out, nil
}

func l2Norm(values []float32) (float64, bool) {
	sum := 0.0
	for _, v := range values {
		if math.IsNaN(float64(v)) || math.IsInf(float64(v), 0) {
			return 0, false
		}
		sum += float64(v) * float64(v)
	}
	norm := math.Sqrt(sum)

	return norm, !math.IsInf(norm, 0) && norm > 0
}

// FormatPgvector formats finite values as a pgvector literal ([v0,v1,...]).
func FormatPgvector(values []float32) string {
	parts := make([]string, len(values))
	for i, v := range values {
		parts[i] = formatFixed8(v)
	}

	return "[" + strings.Join(parts, ",") + "]"
}

func formatFixed8(v float32) string { return strconv.FormatFloat(float64(v), 'f', 8, 32) }
