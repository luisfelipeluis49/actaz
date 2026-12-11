package sealed_test

import (
	"encoding/hex"
	"encoding/json"
	"os"
	"reflect"
	"testing"

	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// vectors is the schema of testdata/rust_vectors.json (scripts/migration/crypto-vectors), written by the Rust code with
// TEST-ONLY keys, and of the file Go writes for the Rust verifier.
type vectors struct {
	Note string            `json:"_note"`
	Keys map[string]string `json:"keys"`
	Cols []colVector       `json:"columns"`
	Vlt  struct {
		Envelopes []envVector  `json:"envelopes"`
		Wrapped   []wrapVector `json:"wrapped_keys"`
	} `json:"vault"`
	Blind  []blindVector `json:"blind_indexes"`
	Legacy struct {
		Phone []map[string]any `json:"phone_hash"`
		Text  []map[string]any `json:"text_hash"`
	} `json:"legacy_sha256"`
}

type colVector struct {
	Cipher    string `json:"cipher"`
	Key       string `json:"key"`
	Kind      string `json:"kind"`
	Plaintext string `json:"plaintext"`
	Payload   string `json:"payload"`
}

type envVector struct {
	Purpose      string `json:"purpose"`
	FirmID       int64  `json:"firm_id"`
	ID           int64  `json:"id"`
	DataKeyHex   string `json:"data_key_hex"`
	AADHex       string `json:"aad_hex"`
	PlaintextHex string `json:"plaintext_hex"`
	EnvelopeHex  string `json:"envelope_hex"`
	DB           string `json:"db"`
}

type wrapVector struct {
	Key        string `json:"key"`
	FirmID     int64  `json:"firm_id"`
	ID         int64  `json:"id"`
	DataKeyHex string `json:"data_key_hex"`
	Wrapped    string `json:"wrapped"`
}

type blindVector struct {
	Label  string `json:"label"`
	FirmID int64  `json:"firm_id"`
	Value  string `json:"value"`
	Index  string `json:"index"`
}

func loadRust(t *testing.T) vectors {
	t.Helper()
	raw, err := os.ReadFile("testdata/rust_vectors.json")
	if err != nil {
		t.Fatal(err)
	}
	var v vectors
	if err := json.Unmarshal(raw, &v); err != nil {
		t.Fatal(err)
	}

	return v
}

// encrypterFor holds the current key, then the previous one: the state of an app after a key rotation.
func encrypterFor(t *testing.T, v vectors, cipherName string) *crypt.Encrypter {
	t.Helper()
	c, err := crypt.ParseCipher(cipherName)
	if err != nil {
		t.Fatal(err)
	}
	e, err := crypt.New(v.Keys["current"], c, v.Keys["previous"])
	if err != nil {
		t.Fatal(err)
	}

	return e
}

func mustHex(t *testing.T, s string) []byte {
	t.Helper()
	b, err := hex.DecodeString(s)
	if err != nil {
		t.Fatal(err)
	}

	return b
}

func TestRustColumnCiphertextsDecryptInGo(t *testing.T) { checkColumns(t, loadRust(t)) }

func checkColumns(t *testing.T, v vectors) {
	t.Helper()
	if len(v.Cols) == 0 {
		t.Fatal("no column vectors")
	}
	for _, c := range v.Cols {
		var got crypt.Encrypted[string]
		if err := got.Decrypt(encrypterFor(t, v, c.Cipher), c.Payload); err != nil {
			t.Fatalf("%s %s %s: %v", c.Cipher, c.Key, c.Kind, err)
		}
		if got.Value != c.Plaintext {
			t.Errorf("%s %s %s: plaintext differs", c.Cipher, c.Key, c.Kind)
		}
		if got.UsesPreviousKey() != (c.Key == "previous") {
			t.Errorf("%s %s: UsesPreviousKey = %v", c.Cipher, c.Key, got.UsesPreviousKey())
		}
	}
}

func TestRustVaultEnvelopesOpenInGo(t *testing.T) { checkEnvelopes(t, loadRust(t)) }

func checkEnvelopes(t *testing.T, v vectors) {
	t.Helper()
	for _, e := range v.Vlt.Envelopes {
		key := [sealed.KeySize]byte(mustHex(t, e.DataKeyHex))
		aad := sealed.AssociatedData(e.FirmID, e.ID, sealed.Purpose(e.Purpose))
		if hex.EncodeToString(aad) != e.AADHex {
			t.Fatalf("%s: AAD layout differs from Rust", e.Purpose)
		}
		got, err := sealed.Open(&key, aad, mustHex(t, e.EnvelopeHex))
		if err != nil || hex.EncodeToString(got) != e.PlaintextHex {
			t.Errorf("%s: open = %v", e.Purpose, err)
		}
		if raw, err := sealed.DecodeEnvelope(e.DB); err != nil || hex.EncodeToString(raw) != e.EnvelopeHex {
			t.Errorf("%s: database form differs from Rust", e.Purpose)
		}
	}
}

func TestRustWrappedDataKeysUnwrapInGo(t *testing.T) { checkWrapped(t, loadRust(t)) }

func checkWrapped(t *testing.T, v vectors) {
	t.Helper()
	keys := rawKeys(t, v)
	for _, w := range v.Vlt.Wrapped {
		key, previous, err := sealed.UnwrapDataKey(keys, w.FirmID, w.ID, w.Wrapped)
		if err != nil || hex.EncodeToString(key[:]) != w.DataKeyHex {
			t.Fatalf("%s: unwrap = %v", w.Key, err)
		}
		if previous != (w.Key == "previous") {
			t.Errorf("%s: usedPrevious = %v", w.Key, previous)
		}
	}
}

func TestRustBlindIndexesMatchGo(t *testing.T) { checkBlind(t, loadRust(t)) }

func checkBlind(t *testing.T, v vectors) {
	t.Helper()
	key := rawKeys(t, v)[0]
	for _, b := range v.Blind {
		if got := sealed.Index(key, b.Label, b.FirmID, b.Value); got != b.Index {
			t.Errorf("%s firm %d: index differs from Rust", b.Label, b.FirmID)
		}
	}
	if len(v.Blind) == 0 {
		t.Fatal("no blind-index vectors")
	}
}

func TestRustUnkeyedHashesMatchGo(t *testing.T) {
	v := loadRust(t)
	p := v.Legacy.Phone[0]
	if got := sealed.PhoneHash(int64(p["firm_id"].(float64)), p["phone"].(string)); got != p["hash"] {
		t.Errorf("phone_hash differs from Rust: %s", got)
	}
	x := v.Legacy.Text[0]
	if got := sealed.TextHash(x["text"].(string)); got != x["hash"] {
		t.Errorf("text_hash differs from Rust: %s", got)
	}
}

func rawKeys(t *testing.T, v vectors) [][]byte {
	t.Helper()

	return encrypterFor(t, v, "aes-256-gcm").Keys()
}

// A non-string Encrypted<T> stores JSON. Rust (serde) and Go must agree on what that JSON means, key order aside.
func TestRustJSONColumnsDecodeAsStructsInGo(t *testing.T) {
	v := loadRust(t)
	seen := 0
	for _, c := range v.Cols {
		if c.Kind == "serde" {
			checkSerde(t, v, c)
			seen++
		}
	}
	if seen != 4 {
		t.Fatalf("expected 4 serde vectors, got %d", seen)
	}
}

func checkSerde(t *testing.T, v vectors, c colVector) {
	t.Helper()
	var got crypt.Encrypted[map[string]any]
	if err := got.Decrypt(encrypterFor(t, v, c.Cipher), c.Payload); err != nil {
		t.Fatalf("%s %s: %v", c.Cipher, c.Key, err)
	}
	var want map[string]any
	if err := json.Unmarshal([]byte(c.Plaintext), &want); err != nil || !reflect.DeepEqual(got.Value, want) {
		t.Errorf("%s %s: decoded %v, want %v", c.Cipher, c.Key, got.Value, want)
	}
}
