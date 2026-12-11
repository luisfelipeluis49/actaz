package crypto

// WrapDataKey wraps a document's data key under the current application key (keys[0]), bound to the firm and the
// document id. The result is the `v1:` string stored in `data_key_encrypted`.
func WrapDataKey(appKeys [][]byte, firmID, id int64, dataKey *[KeySize]byte) (string, error) {
	if len(appKeys) == 0 {
		return "", ErrKey
	}
	wrapKey := DeriveWrapKey(appKeys[0])
	envelope, err := Seal(&wrapKey, AssociatedData(firmID, id, PurposeWrappedKey), dataKey[:])
	if err != nil {
		return "", err
	}

	return EncodeEnvelope(envelope), nil
}

// UnwrapDataKey opens a wrapped data key with the current key, then each previous key (appKeys is the current key
// followed by APP_PREVIOUS_KEYS). usedPrevious reports that a previous key was needed, so rotation must re-wrap it.
func UnwrapDataKey(appKeys [][]byte, firmID, id int64, stored string) (key [KeySize]byte, usedPrevious bool, err error) {
	envelope, err := DecodeEnvelope(stored)
	if err != nil {
		return key, false, err
	}
	aad := AssociatedData(firmID, id, PurposeWrappedKey)
	for i, appKey := range appKeys {
		wrapKey := DeriveWrapKey(appKey)
		plaintext, openErr := Open(&wrapKey, aad, envelope)
		if openErr == nil && len(plaintext) == KeySize {
			return [KeySize]byte(plaintext), i > 0, nil
		}
	}

	return key, false, ErrDecrypt
}

// SealFor encrypts a document's title or content under its data key, bound to the firm, the id and the purpose.
func SealFor(dataKey *[KeySize]byte, firmID, id int64, purpose Purpose, plaintext []byte) ([]byte, error) {
	return Seal(dataKey, AssociatedData(firmID, id, purpose), plaintext)
}

// OpenFor is the inverse of SealFor.
func OpenFor(dataKey *[KeySize]byte, firmID, id int64, purpose Purpose, envelope []byte) ([]byte, error) {
	return Open(dataKey, AssociatedData(firmID, id, purpose), envelope)
}
