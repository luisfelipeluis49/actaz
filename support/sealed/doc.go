// Package crypto holds the ActaZ crypto contract that the Go app shares with the Rust app it replaces
// (docs/migration/crypto-parity.md): the Vault envelope, the keyed blind indexes and the registry of encrypted columns.
//
// Column encryption itself is the framework's go.laravel.com/crypt, which reads and writes the same payload as
// laravel-rust 0.3.0. Declare a column field as crypt.Encrypted[T] with the tag json:"-", never log or format its
// Value, and never put it in an error message (AGENTS.md rule 3).
//
// Nothing here logs, formats or returns key material or plaintext in an error: failures are the sentinel errors below.
package sealed

import "errors"

var (
	// ErrDecrypt means a value did not authenticate: a wrong key, a changed byte, or a different firm, row or purpose.
	ErrDecrypt = errors.New("sealed: the value could not be decrypted")
	// ErrFormat means a stored value is not in the expected envelope format.
	ErrFormat = errors.New("sealed: the stored value is not a valid envelope")
	// ErrKey means the application key is unusable (missing, or not 32 bytes for the Vault).
	ErrKey = errors.New("sealed: the application key is not valid for this use")
)
