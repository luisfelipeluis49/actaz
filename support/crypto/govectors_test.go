package crypto_test

import (
	"encoding/hex"
	"encoding/json"
	"os"
	"testing"

	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/support/crypto"
)

const goVectorsEnv = "CRYPTO_GO_VECTORS_OUT"

// TestWriteGoVectors writes Go-produced ciphertexts for the Rust verifier when CRYPTO_GO_VECTORS_OUT names a file:
//
//	CRYPTO_GO_VECTORS_OUT=$PWD/go_vectors.json go test ./support/crypto -run TestWriteGoVectors
//	cargo run --offline --manifest-path scripts/migration/crypto-vectors/Cargo.toml -- verify go_vectors.json
//
// Without the variable it only checks that Go reads back what it wrote.
func TestWriteGoVectors(t *testing.T) {
	rust := loadRust(t)
	out := vectors{Note: "TEST-ONLY keys. Go-written vectors.", Keys: rust.Keys}
	out.Cols = goColumns(t, rust)
	out.Vlt.Envelopes, out.Vlt.Wrapped = goVault(t, rawKeys(t, rust))
	out.Blind = goBlind(rawKeys(t, rust)[0])

	path := os.Getenv(goVectorsEnv)
	if path == "" {
		t.Skip(goVectorsEnv + " is not set")
	}
	raw, err := json.MarshalIndent(out, "", "  ")
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, raw, 0o600); err != nil {
		t.Fatal(err)
	}
}

func goColumns(t *testing.T, rust vectors) []colVector {
	t.Helper()
	var cols []colVector
	for _, cipherName := range []string{"aes-256-cbc", "aes-256-gcm"} {
		for _, which := range []string{"current", "previous"} {
			c, _ := crypt.ParseCipher(cipherName)
			e, err := crypt.New(rust.Keys[which], c)
			if err != nil {
				t.Fatal(err)
			}
			for _, plain := range []string{"segredo ç ã é 123", `{"login":"u","password":"p\"ç"}`, ""} {
				cols = append(cols, colVector{Cipher: c.String(), Key: which, Kind: "string", Plaintext: plain, Payload: e.EncryptString(plain)})
			}
		}
	}

	return cols
}

func goVault(t *testing.T, keys [][]byte) ([]envVector, []wrapVector) {
	t.Helper()
	dataKey := [crypto.KeySize]byte{7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7}
	var envs []envVector
	for _, p := range []crypto.Purpose{crypto.PurposeTitle, crypto.PurposeContent, crypto.PurposeWrappedKey} {
		plain := []byte("vault " + string(p) + " ç")
		sealed, err := crypto.SealFor(&dataKey, 42, 9001, p, plain)
		if err != nil {
			t.Fatal(err)
		}
		envs = append(envs, envVector{Purpose: string(p), FirmID: 42, ID: 9001, DataKeyHex: hex.EncodeToString(dataKey[:]),
			AADHex: hex.EncodeToString(crypto.AssociatedData(42, 9001, p)), PlaintextHex: hex.EncodeToString(plain),
			EnvelopeHex: hex.EncodeToString(sealed), DB: crypto.EncodeEnvelope(sealed)})
	}

	return envs, goWrapped(t, keys, &dataKey)
}

func goWrapped(t *testing.T, keys [][]byte, dataKey *[crypto.KeySize]byte) []wrapVector {
	t.Helper()
	wrapped := []wrapVector{}
	for i, which := range []string{"current", "previous"} {
		w, err := crypto.WrapDataKey([][]byte{keys[i]}, 42, 9001, dataKey)
		if err != nil {
			t.Fatal(err)
		}
		wrapped = append(wrapped, wrapVector{Key: which, FirmID: 42, ID: 9001, DataKeyHex: hex.EncodeToString(dataKey[:]), Wrapped: w})
	}

	return wrapped
}

func goBlind(key []byte) []blindVector {
	labels := []string{crypto.LabelCNJ, crypto.LabelMovementDigest, crypto.LabelConflictDocument, crypto.LabelConflictHit, crypto.LabelConflictSnapshot}
	var out []blindVector
	for _, l := range labels {
		for _, firm := range []int64{1, 2} {
			out = append(out, blindVector{Label: l, FirmID: firm, Value: "0000001-02.2026.8.26.0100", Index: crypto.Index(key, l, firm, "0000001-02.2026.8.26.0100")})
		}
	}

	return out
}
