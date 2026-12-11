package crypto

import (
	"crypto/sha256"
	"encoding/hex"
	"strconv"
)

// PhoneHash is the Rust app's `phone_hash`: hex SHA-256 of "{firm_id}:{normalized phone}" (src/services/whatsapp/webhook.rs).
// It is UNKEYED, so the small space of Brazilian phone numbers can be brute-forced from a database copy: issue #228
// moves it to a keyed Index with its own versioned label. Until then the column must hold this exact value or a Go
// lookup would miss rows written by Rust, so this function exists for parity and for the recompute command that #228
// adds. Do not use it for new columns.
func PhoneHash(firmID int64, normalizedPhone string) string {
	sum := sha256.Sum256([]byte(strconv.FormatInt(firmID, 10) + ":" + normalizedPhone))

	return hex.EncodeToString(sum[:])
}

// TextHash is the Rust app's `contact_consents.text_hash`: hex SHA-256 of the consent text shown to the person. The
// text is public, so the hash is not personal data (#228 asks to document that decision per column).
func TextHash(text string) string {
	sum := sha256.Sum256([]byte(text))

	return hex.EncodeToString(sum[:])
}
