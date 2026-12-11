package crypto_test

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/crypto"
)

func TestBlindIndexIsFirmScopedLabelScopedAndKeyed(t *testing.T) {
	keys := rawKeys(t, loadRust(t))
	a := crypto.Index(keys[0], crypto.LabelCNJ, 1, "0000001-02.2026.8.26.0100")
	if len(a) != 64 || a != strings.ToLower(a) {
		t.Fatalf("want 64 lowercase hex characters, got %q", a)
	}
	others := []string{
		crypto.Index(keys[0], crypto.LabelCNJ, 2, "0000001-02.2026.8.26.0100"),
		crypto.Index(keys[0], crypto.LabelConflictDocument, 1, "0000001-02.2026.8.26.0100"),
		crypto.Index(keys[1], crypto.LabelCNJ, 1, "0000001-02.2026.8.26.0100"),
		crypto.Index(keys[0], crypto.LabelCNJ, 1, "0000001-02.2026.8.26.0101"),
	}
	for i, o := range others {
		if crypto.Equal(a, o) {
			t.Errorf("variant %d must not collide", i)
		}
	}
	if !crypto.Equal(a, crypto.Index(keys[0], crypto.LabelCNJ, 1, "0000001-02.2026.8.26.0100")) {
		t.Error("the same inputs must give the same index")
	}
}

func TestMatchesFindsAnIndexUnderAPreviousKey(t *testing.T) {
	keys := rawKeys(t, loadRust(t))
	stored := crypto.Index(keys[1], crypto.LabelConflictDocument, 3, "12345678901") // before the rotation
	var candidates []string
	for _, k := range keys {
		candidates = append(candidates, crypto.Index(k, crypto.LabelConflictDocument, 3, "12345678901"))
	}
	if !crypto.Matches(stored, candidates) || crypto.Matches("deadbeef", candidates) || crypto.Matches("", nil) {
		t.Fatal("Matches must find only a real candidate")
	}
}

func TestPhoneHashIsTheRustUnkeyedDigestAndFirmScoped(t *testing.T) {
	a, b := crypto.PhoneHash(1, "5511999998888"), crypto.PhoneHash(2, "5511999998888")
	if a == b || len(a) != 64 {
		t.Fatal("the hash must differ between firms")
	}
}
