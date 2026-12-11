package crypto_test

import (
	"bytes"
	"errors"
	"strings"
	"testing"

	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/support/crypto"
)

func testDataKey(t *testing.T) *[crypto.KeySize]byte {
	t.Helper()
	key, err := crypto.NewDataKey()
	if err != nil {
		t.Fatal(err)
	}

	return &key
}

func TestVaultEnvelopeIsBoundToFirmIDAndPurpose(t *testing.T) {
	key := testDataKey(t)
	sealed, err := crypto.SealFor(key, 1, 10, crypto.PurposeContent, []byte("sealed text"))
	if err != nil {
		t.Fatal(err)
	}
	cases := map[string]struct {
		firm, id int64
		purpose  crypto.Purpose
	}{
		"other firm":    {2, 10, crypto.PurposeContent},
		"other id":      {1, 11, crypto.PurposeContent},
		"other purpose": {1, 10, crypto.PurposeTitle},
	}
	for name, c := range cases {
		if _, err := crypto.OpenFor(key, c.firm, c.id, c.purpose, sealed); !errors.Is(err, crypto.ErrDecrypt) {
			t.Errorf("%s: err = %v, want ErrDecrypt", name, err)
		}
	}
	if got, err := crypto.OpenFor(key, 1, 10, crypto.PurposeContent, sealed); err != nil || string(got) != "sealed text" {
		t.Errorf("the right binding must open: %v", err)
	}
}

func TestVaultEnvelopeRejectsWrongKeysAndDamage(t *testing.T) {
	key, other := testDataKey(t), testDataKey(t)
	sealed, _ := crypto.SealFor(key, 1, 10, crypto.PurposeTitle, []byte("x"))
	aad := crypto.AssociatedData(1, 10, crypto.PurposeTitle)
	if _, err := crypto.Open(other, aad, sealed); !errors.Is(err, crypto.ErrDecrypt) {
		t.Errorf("wrong key: %v", err)
	}
	flipped := bytes.Clone(sealed)
	flipped[len(flipped)-1] ^= 1
	if _, err := crypto.Open(key, aad, flipped); !errors.Is(err, crypto.ErrDecrypt) {
		t.Errorf("changed tag: %v", err)
	}
	for _, bad := range [][]byte{nil, sealed[:20], append([]byte("XXXXXXXX"), sealed[8:]...)} {
		if _, err := crypto.Open(key, aad, bad); !errors.Is(err, crypto.ErrFormat) {
			t.Errorf("malformed envelope: %v", err)
		}
	}
}

func TestEnvelopesNeverRepeatANonce(t *testing.T) {
	key := testDataKey(t)
	a, _ := crypto.Seal(key, nil, []byte("same"))
	b, _ := crypto.Seal(key, nil, []byte("same"))
	if bytes.Equal(a, b) {
		t.Fatal("two seals of one plaintext must differ")
	}
}

func TestWrongApplicationKeyCannotUnwrap(t *testing.T) {
	keys := rawKeys(t, loadRust(t))
	dk := testDataKey(t)
	wrapped, err := crypto.WrapDataKey(keys[:1], 1, 10, dk)
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := crypto.UnwrapDataKey(keys[1:], 1, 10, wrapped); !errors.Is(err, crypto.ErrDecrypt) {
		t.Errorf("wrong app key: %v", err)
	}
	for _, c := range [][2]int64{{2, 10}, {1, 11}} {
		if _, _, err := crypto.UnwrapDataKey(keys[:1], c[0], c[1], wrapped); !errors.Is(err, crypto.ErrDecrypt) {
			t.Errorf("a wrapped key moved to firm %d id %d must fail: %v", c[0], c[1], err)
		}
	}
}

func TestRotationRewrapsUnderTheCurrentKey(t *testing.T) {
	keys := rawKeys(t, loadRust(t)) // current, previous
	dk := testDataKey(t)
	old, _ := crypto.WrapDataKey(keys[1:], 5, 6, dk) // written before the rotation
	got, usedPrevious, err := crypto.UnwrapDataKey(keys, 5, 6, old)
	if err != nil || !usedPrevious || got != *dk {
		t.Fatalf("before rotation: %v previous=%v", err, usedPrevious)
	}
	fresh, _ := crypto.WrapDataKey(keys, 5, 6, &got)
	again, usedPrevious, err := crypto.UnwrapDataKey(keys[:1], 5, 6, fresh) // the old key is gone
	if err != nil || usedPrevious || again != *dk {
		t.Fatalf("after rotation: %v previous=%v", err, usedPrevious)
	}
}

// Column encryption is NOT bound to firm, table or column in Rust (framework AES with empty AAD; issue #254 tracks the
// fix). Go reads and writes the same format, so a ciphertext moved elsewhere still opens. This pins today's behaviour,
// like tests/column_encryption_binding.rs in the Rust app; #254 will flip it.
func TestColumnCiphertextIsNotBoundToFirmOrColumn(t *testing.T) {
	v := loadRust(t)
	e := encrypterFor(t, v, "aes-256-gcm")
	moved := crypt.NewEncrypted("firm A secret")
	payload, err := moved.Encrypt(e)
	if err != nil {
		t.Fatal(err)
	}
	var other crypt.Encrypted[string] // read as another firm's, another table's column
	if err := other.Decrypt(e, payload); err != nil || other.Value != "firm A secret" {
		t.Fatalf("current behaviour (no AAD): %v", err)
	}
}

func TestColumnDecryptionRejectsWrongKeyAndChangedPayload(t *testing.T) {
	v := loadRust(t)
	for _, c := range v.Cols[:2] {
		wrong, _ := crypt.New(strings.Replace(v.Keys["current"], "V", "W", 1), mustCipher(t, c.Cipher))
		var got crypt.Encrypted[string]
		if err := got.Decrypt(wrong, c.Payload); err == nil {
			t.Errorf("%s: a wrong key must fail", c.Cipher)
		}
		if err := got.Decrypt(encrypterFor(t, v, c.Cipher), c.Payload[:len(c.Payload)-8]+"AAAAAAAA"); err == nil {
			t.Errorf("%s: a changed payload must fail", c.Cipher)
		}
	}
}

func TestColumnFailuresNameNeitherKeyNorPlaintext(t *testing.T) {
	v := loadRust(t)
	var got crypt.Encrypted[string]
	err := got.Decrypt(encrypterFor(t, v, "aes-256-cbc"), "not a payload")
	if err == nil || strings.Contains(err.Error(), v.Cols[0].Plaintext) || strings.Contains(err.Error(), "TEST-ONLY") {
		t.Fatalf("error = %v", err)
	}
	if s := strings.TrimSpace(formatted(crypt.NewEncrypted("hunter2"))); strings.Contains(s, "hunter2") {
		t.Errorf("an Encrypted value must print redacted, got %q", s)
	}
}

func mustCipher(t *testing.T, name string) crypt.Cipher {
	t.Helper()
	c, err := crypt.ParseCipher(name)
	if err != nil {
		t.Fatal(err)
	}

	return c
}
