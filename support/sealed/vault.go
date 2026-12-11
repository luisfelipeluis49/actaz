package sealed

import (
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"encoding/binary"
	"strings"
)

// Vault envelope (src/services/vault.rs at tag rust-final): `ACTAZVLT` | 0x01 | 12-byte nonce | AES-256-GCM
// ciphertext and tag. Database columns hold `v1:` + base64 of the envelope; objects in storage hold the raw envelope.
const (
	envelopePrefix = "ACTAZVLT"
	formatVersion  = 1
	nonceSize      = 12
	tagSize        = 16
	headerSize     = len(envelopePrefix) + 1 + nonceSize
	dbPrefix       = "v1:"
	appKeyDomain   = "actaz.vault.app-key.v1\x00"
	aadDomain      = "actaz-vault\x00"
)

// KeySize is the size of a Vault data key and of the key derived from APP_KEY.
const KeySize = 32

// Purpose says what an envelope holds. It is part of the AAD, so an envelope never opens as another purpose.
type Purpose string

// The purposes the Rust app uses.
const (
	PurposeTitle      Purpose = "title"
	PurposeContent    Purpose = "content"
	PurposeWrappedKey Purpose = "wrapped-key"
)

// AssociatedData is the AAD of an envelope bound to firmID, the object id and the purpose:
// `actaz-vault\0` | 0x01 | firm (i64 BE) | id (i64 BE) | len(purpose) (u16 BE) | purpose.
func AssociatedData(firmID, id int64, purpose Purpose) []byte {
	aad := make([]byte, 0, len(aadDomain)+1+8+8+2+len(purpose))
	aad = append(aad, aadDomain...)
	aad = append(aad, formatVersion)
	aad = binary.BigEndian.AppendUint64(aad, uint64(firmID))
	aad = binary.BigEndian.AppendUint64(aad, uint64(id))
	aad = binary.BigEndian.AppendUint16(aad, uint16(len(purpose)))

	return append(aad, purpose...)
}

// NewDataKey returns a fresh random per-document data key.
func NewDataKey() ([KeySize]byte, error) {
	var key [KeySize]byte
	_, err := rand.Read(key[:])

	return key, err
}

// Seal encrypts plaintext under key, binding aad, with a random nonce.
func Seal(key *[KeySize]byte, aad, plaintext []byte) ([]byte, error) {
	var nonce [nonceSize]byte
	if _, err := rand.Read(nonce[:]); err != nil {
		return nil, err
	}

	return sealWithNonce(key, nonce, aad, plaintext)
}

func sealWithNonce(key *[KeySize]byte, nonce [nonceSize]byte, aad, plaintext []byte) ([]byte, error) {
	gcm, err := newGCM(key[:])
	if err != nil {
		return nil, err
	}
	out := make([]byte, 0, headerSize+len(plaintext)+tagSize)
	out = append(out, envelopePrefix...)
	out = append(out, formatVersion)
	out = append(out, nonce[:]...)

	return gcm.Seal(out, nonce[:], plaintext, aad), nil
}

// Open decrypts an envelope. Any failure, whatever its cause, is ErrFormat or ErrDecrypt. ErrKey cannot occur here: the
// [KeySize]byte type is always a valid AES-256 key, so newGCM never rejects it.
func Open(key *[KeySize]byte, aad, envelope []byte) ([]byte, error) {
	if len(envelope) < headerSize+tagSize || string(envelope[:len(envelopePrefix)]) != envelopePrefix ||
		envelope[len(envelopePrefix)] != formatVersion {
		return nil, ErrFormat
	}
	gcm, err := newGCM(key[:])
	if err != nil {
		return nil, err
	}
	nonce := envelope[len(envelopePrefix)+1 : headerSize]
	plaintext, err := gcm.Open(nil, nonce, envelope[headerSize:], aad)
	if err != nil {
		return nil, ErrDecrypt
	}

	return plaintext, nil
}

func newGCM(key []byte) (cipher.AEAD, error) {
	block, err := aes.NewCipher(key)
	if err != nil {
		return nil, ErrKey
	}

	return cipher.NewGCM(block)
}

// EncodeEnvelope is the database form of an envelope: `v1:` + standard base64.
func EncodeEnvelope(envelope []byte) string {
	return dbPrefix + base64.StdEncoding.EncodeToString(envelope)
}

// DecodeEnvelope reverses EncodeEnvelope.
func DecodeEnvelope(stored string) ([]byte, error) {
	encoded, ok := strings.CutPrefix(stored, dbPrefix)
	if !ok {
		return nil, ErrFormat
	}
	envelope, err := base64.StdEncoding.DecodeString(encoded)
	if err != nil {
		return nil, ErrFormat
	}

	return envelope, nil
}

// DeriveWrapKey is the key that wraps data keys: SHA-256(`actaz.vault.app-key.v1\0` | raw APP_KEY bytes).
func DeriveWrapKey(appKey []byte) [KeySize]byte {
	h := sha256.New()
	h.Write([]byte(appKeyDomain))
	h.Write(appKey)

	return [KeySize]byte(h.Sum(nil))
}
