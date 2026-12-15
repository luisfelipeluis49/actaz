package portal

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"strings"

	"go.laravel.com/crypt"
)

// Sha256Hex returns the lowercase hex SHA-256 digest of input.
func Sha256Hex(input string) string {
	sum := sha256.Sum256([]byte(input))
	return hex.EncodeToString(sum[:])
}

// NormalizeEmail trims whitespace and lowercases an email address.
func NormalizeEmail(email string) string {
	return strings.ToLower(strings.TrimSpace(email))
}

// EmailHash computes the firm-scoped lookup hash for an email address.
func EmailHash(firmID int64, email string) string {
	return Sha256Hex(fmt.Sprintf("%d:%s", firmID, NormalizeEmail(email)))
}

// GenerateToken returns 32 cryptographically random bytes encoded as hex.
func GenerateToken() (string, error) {
	var buf [32]byte
	if _, err := rand.Read(buf[:]); err != nil {
		return "", err
	}
	return hex.EncodeToString(buf[:]), nil
}

// GenerateOTPCode returns a cryptographically random 6-digit code.
func GenerateOTPCode() (string, error) {
	var buf [4]byte
	if _, err := rand.Read(buf[:]); err != nil {
		return "", err
	}
	num := binary.BigEndian.Uint32(buf[:]) % 1_000_000
	return fmt.Sprintf("%06d", num), nil
}

// ConstTimeEq compares two strings in constant time.
func ConstTimeEq(a, b string) bool {
	return len(a) == len(b) && subtle.ConstantTimeCompare([]byte(a), []byte(b)) == 1
}

func encryptOptional(ctx context.Context, value *string) (*string, error) {
	if value == nil {
		return nil, nil
	}
	trimmed := strings.TrimSpace(*value)
	if trimmed == "" {
		return nil, nil
	}
	enc, err := crypt.EncryptString(ctx, trimmed)
	if err != nil {
		return nil, err
	}
	return &enc, nil
}
