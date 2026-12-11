package sealed

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"

	"go.laravel.com/crypt"
)

// Blind-index labels, byte for byte as in the Rust app (src/support/blind_index.rs, src/services/crm_conflicts).
// A label is versioned and domain-separates one index from another; never reuse or edit one.
const (
	LabelCNJ              = "actaz.legal-cases.cnj-index.v1"
	LabelMovementDigest   = "actaz.process-movements.raw-hash.v1"
	LabelConflictDocument = "actaz.crm.conflict-document.v1"
	LabelConflictHit      = "actaz.crm.conflict-hit.v1"
	LabelConflictSnapshot = "actaz.crm.conflict-snapshot.v1"
)

// Index is HMAC-SHA256(subkey, firmID(i64 BE) | value) as lowercase hex, where subkey = HMAC-SHA256(key, label) and
// key is the raw APP_KEY bytes. Including the firm keeps one value from correlating across firms.
func Index(key []byte, label string, firmID int64, value string) string {
	subkey := hmac.New(sha256.New, key)
	subkey.Write([]byte(label))

	mac := hmac.New(sha256.New, subkey.Sum(nil))
	mac.Write(binary.BigEndian.AppendUint64(nil, uint64(firmID)))
	mac.Write([]byte(value))

	return hex.EncodeToString(mac.Sum(nil))
}

// Equal compares two stored indexes in constant time.
func Equal(a, b string) bool {
	return hmac.Equal([]byte(a), []byte(b))
}

// AppKeys returns the current application key followed by APP_PREVIOUS_KEYS, as raw bytes.
func AppKeys(ctx context.Context) ([][]byte, error) {
	encrypter, err := crypt.From(ctx)
	if err != nil {
		return nil, ErrKey
	}

	return encrypter.Keys(), nil
}

// IndexOf is Index under the current application key.
func IndexOf(ctx context.Context, label string, firmID int64, value string) (string, error) {
	keys, err := AppKeys(ctx)
	if err != nil || len(keys) == 0 {
		return "", ErrKey
	}

	return Index(keys[0], label, firmID, value), nil
}

// Candidates returns the index of value under the current key and every previous key. Look a value up with all of
// them between a key rotation and the rotation command, since stored indexes still use the old key until recomputed.
func Candidates(ctx context.Context, label string, firmID int64, value string) ([]string, error) {
	keys, err := AppKeys(ctx)
	if err != nil {
		return nil, err
	}
	out := make([]string, 0, len(keys))
	for _, key := range keys {
		out = append(out, Index(key, label, firmID, value))
	}

	return out, nil
}

// Matches reports whether stored equals any of the candidates, comparing each in constant time.
func Matches(stored string, candidates []string) bool {
	found := false
	for _, candidate := range candidates {
		if Equal(stored, candidate) {
			found = true
		}
	}

	return found
}
