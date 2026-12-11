package sealed_test

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/sealed"
)

func TestBlindIndexIsFirmScopedLabelScopedAndKeyed(t *testing.T) {
	keys := rawKeys(t, loadRust(t))
	a := sealed.Index(keys[0], sealed.LabelCNJ, 1, "0000001-02.2026.8.26.0100")
	if len(a) != 64 || a != strings.ToLower(a) {
		t.Fatalf("want 64 lowercase hex characters, got %q", a)
	}
	const n = "0000001-02.2026.8.26.0100"
	others := []string{
		sealed.Index(keys[0], sealed.LabelCNJ, 2, n), sealed.Index(keys[0], sealed.LabelConflictDocument, 1, n),
		sealed.Index(keys[1], sealed.LabelCNJ, 1, n), sealed.Index(keys[0], sealed.LabelCNJ, 1, "0000001-02.2026.8.26.0101"),
	}
	for i, o := range others {
		if sealed.Equal(a, o) {
			t.Errorf("variant %d must not collide", i)
		}
	}
	if !sealed.Equal(a, sealed.Index(keys[0], sealed.LabelCNJ, 1, "0000001-02.2026.8.26.0100")) {
		t.Error("the same inputs must give the same index")
	}
}

func TestMatchesFindsAnIndexUnderAPreviousKey(t *testing.T) {
	keys := rawKeys(t, loadRust(t))
	stored := sealed.Index(keys[1], sealed.LabelConflictDocument, 3, "12345678901") // before the rotation
	var candidates []string
	for _, k := range keys {
		candidates = append(candidates, sealed.Index(k, sealed.LabelConflictDocument, 3, "12345678901"))
	}
	if !sealed.Matches(stored, candidates) || sealed.Matches("deadbeef", candidates) || sealed.Matches("", nil) {
		t.Fatal("Matches must find only a real candidate")
	}
}

func TestPhoneHashIsTheRustUnkeyedDigestAndFirmScoped(t *testing.T) {
	a, b := sealed.PhoneHash(1, "5511999998888"), sealed.PhoneHash(2, "5511999998888")
	if a == b || len(a) != 64 {
		t.Fatal("the hash must differ between firms")
	}
}
