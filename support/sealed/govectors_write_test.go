//go:build vectors

package sealed_test

import (
	"encoding/json"
	"os"
	"testing"
)

// TestWriteGoVectors writes the Go-produced vectors for the Rust verifier. It is behind the `vectors` build tag so a
// plain `go test` never writes files:
//
//	CRYPTO_GO_VECTORS_OUT=$PWD/go_vectors.json go test -tags vectors ./support/sealed -run TestWriteGoVectors
//	cargo run --offline --manifest-path scripts/migration/crypto-vectors/Cargo.toml -- verify go_vectors.json
func TestWriteGoVectors(t *testing.T) {
	path := os.Getenv("CRYPTO_GO_VECTORS_OUT")
	if path == "" {
		t.Fatal("set CRYPTO_GO_VECTORS_OUT to the file to write")
	}
	raw, err := json.MarshalIndent(buildGoVectors(t), "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, raw, 0o600); err != nil {
		t.Fatal(err)
	}
}
