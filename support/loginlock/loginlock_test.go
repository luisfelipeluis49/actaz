package loginlock

import "testing"

func TestKeysIgnoreCaseAndSurroundingSpaces(t *testing.T) {
	if pairKey("  Ana@Example.COM ", " 203.0.113.9 ") != pairKey("ana@example.com", "203.0.113.9") {
		t.Error("pairKey depends on the case or the spaces of its input")
	}

	if globalKey("  Ana@Example.COM ") != globalKey("ana@example.com") {
		t.Error("globalKey depends on the case or the spaces of its input")
	}
}

func TestKeysDifferByPairAndNeverCollideWithTheGlobalKey(t *testing.T) {
	if pairKey("a@b.c", "1.1.1.1") == pairKey("a@b.c", "2.2.2.2") {
		t.Error("two IPs share a lock key")
	}

	if pairKey("a@b.c", "global") == globalKey("a@b.c") || globalKey("a@b.c") == globalKey("x@b.c") {
		t.Error("global key collides")
	}
}
