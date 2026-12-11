package sealed_test

import (
	"encoding/hex"
	"testing"

	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// TestGoWrittenVectorsReadBackInGo builds the vectors the Go code writes (the ones the Rust verifier checks, see
// govectors_write_test.go) and reads every one back: a regression in Seal, Wrap, Index or the column encrypter fails
// here, in the normal run, without the Rust toolchain.
func TestGoWrittenVectorsReadBackInGo(t *testing.T) {
	v := buildGoVectors(t)
	checkColumns(t, v)
	checkEnvelopes(t, v)
	checkWrapped(t, v)
	checkBlind(t, v)
}

// buildGoVectors produces Go ciphertexts under the same test-only keys as the Rust fixture.
func buildGoVectors(t *testing.T) vectors {
	t.Helper()
	rust := loadRust(t)
	out := vectors{Note: "TEST-ONLY keys. Go-written vectors.", Keys: rust.Keys}
	out.Cols = goColumns(t, rust)
	out.Vlt.Envelopes, out.Vlt.Wrapped = goVault(t, rawKeys(t, rust))
	out.Blind = goBlind(rawKeys(t, rust)[0])

	return out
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
	dataKey := [sealed.KeySize]byte{7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7}
	var envs []envVector
	for _, p := range []sealed.Purpose{sealed.PurposeTitle, sealed.PurposeContent, sealed.PurposeWrappedKey} {
		plain := []byte("vault " + string(p) + " ç")
		box, err := sealed.SealFor(&dataKey, 42, 9001, p, plain)
		if err != nil {
			t.Fatal(err)
		}
		envs = append(envs, envVector{Purpose: string(p), FirmID: 42, ID: 9001, DataKeyHex: hex.EncodeToString(dataKey[:]),
			AADHex: hex.EncodeToString(sealed.AssociatedData(42, 9001, p)), PlaintextHex: hex.EncodeToString(plain),
			EnvelopeHex: hex.EncodeToString(box), DB: sealed.EncodeEnvelope(box)})
	}

	return envs, goWrapped(t, keys, &dataKey)
}

func goWrapped(t *testing.T, keys [][]byte, dataKey *[sealed.KeySize]byte) []wrapVector {
	t.Helper()
	wrapped := []wrapVector{}
	for i, which := range []string{"current", "previous"} {
		w, err := sealed.WrapDataKey([][]byte{keys[i]}, 42, 9001, dataKey)
		if err != nil {
			t.Fatal(err)
		}
		wrapped = append(wrapped, wrapVector{Key: which, FirmID: 42, ID: 9001, DataKeyHex: hex.EncodeToString(dataKey[:]), Wrapped: w})
	}

	return wrapped
}

func goBlind(key []byte) []blindVector {
	labels := []string{sealed.LabelCNJ, sealed.LabelMovementDigest, sealed.LabelConflictDocument, sealed.LabelConflictHit, sealed.LabelConflictSnapshot}
	var out []blindVector
	for _, l := range labels {
		for _, firm := range []int64{1, 2} {
			out = append(out, blindVector{Label: l, FirmID: firm, Value: "0000001-02.2026.8.26.0100", Index: sealed.Index(key, l, firm, "0000001-02.2026.8.26.0100")})
		}
	}

	return out
}
