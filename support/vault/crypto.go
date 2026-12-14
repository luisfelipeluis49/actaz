package vault

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"strings"

	"github.com/google/uuid"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

var errIntegrity = errors.New("vault: stored object failed integrity check")

// PreparedDocument holds an encrypted object written to storage, ready for DB insert.
type PreparedDocument struct {
	ID               int64
	FirmID           int64
	TitleEncrypted   string
	DataKeyEncrypted string
	Disk             string
	StoragePath      string
	MimeType         string
	SizeBytes        int64
	Sha256           string
}

// Title decrypts the Vault document's title under its wrapped data key.
func Title(ctx context.Context, doc *models.VaultDocument) (string, error) {
	appKeys, err := sealed.AppKeys(ctx)
	if err != nil {
		return "", err
	}
	dataKey, _, err := sealed.UnwrapDataKey(appKeys, doc.FirmID, doc.ID, doc.DataKeyEncrypted)
	if err != nil {
		return "", err
	}
	envelope, err := sealed.DecodeEnvelope(doc.TitleEncrypted)
	if err != nil {
		return "", err
	}
	plain, err := sealed.OpenFor(&dataKey, doc.FirmID, doc.ID, sealed.PurposeTitle, envelope)

	return string(plain), err
}

// Contents reads, decrypts and verifies a VaultDocument's stored file bytes.
func Contents(ctx context.Context, doc *models.VaultDocument) ([]byte, error) {
	return openAndVerify(ctx, objectRef{
		disk: doc.Disk, path: doc.StoragePath, firmID: doc.FirmID, docID: doc.ID,
		wrappedKey: doc.DataKeyEncrypted, mimeType: doc.MimeType, size: doc.SizeBytes, sha256: doc.Sha256,
	})
}

// ReadVersionBytes reads, decrypts and verifies a VaultDocumentVersion's bytes.
func ReadVersionBytes(ctx context.Context, ver *models.VaultDocumentVersion) ([]byte, error) {
	return openAndVerify(ctx, objectRef{
		disk: ver.Disk, path: ver.StoragePath, firmID: ver.FirmID, docID: ver.DocumentID,
		wrappedKey: ver.DataKeyEncrypted, mimeType: ver.MimeType, size: ver.SizeBytes, sha256: ver.Sha256,
	})
}

type objectRef struct {
	disk, path, wrappedKey, mimeType, sha256 string
	firmID, docID, size                      int64
}

func openAndVerify(ctx context.Context, ref objectRef) ([]byte, error) {
	if ref.disk != DiskName && ref.disk != FilingProofsDisk {
		return nil, errIntegrity
	}
	encrypted, err := storage.Use(ref.disk).GetWithLimit(ctx, ref.path, MaxCiphertextBytes)
	if err != nil {
		return nil, err
	}
	plain, err := decryptContent(ctx, ref.firmID, ref.docID, ref.wrappedKey, encrypted)
	if err != nil || !matchesMetadata(plain, ref.size, ref.sha256, ref.mimeType) {
		return nil, errIntegrity
	}

	return plain, nil
}

func decryptContent(ctx context.Context, firmID, docID int64, wrappedKey string, encrypted []byte) ([]byte, error) {
	appKeys, err := sealed.AppKeys(ctx)
	if err != nil {
		return nil, err
	}
	dataKey, _, err := sealed.UnwrapDataKey(appKeys, firmID, docID, wrappedKey)
	if err != nil {
		return nil, err
	}

	return sealed.OpenFor(&dataKey, firmID, docID, sealed.PurposeContent, encrypted)
}

func matchesMetadata(plain []byte, size int64, sum, mimeType string) bool {
	if int64(len(plain)) != size || !ValidStoredMime(plain, mimeType) {
		return false
	}
	digest := sha256.Sum256(plain)

	return hex.EncodeToString(digest[:]) == sum
}

// PrepareDocument sniffs PDF/JPEG/PNG and writes the encrypted object to the vault disk.
func PrepareDocument(ctx context.Context, firmID, docID int64, title string, data []byte) (PreparedDocument, error) {
	mimeType := SniffMime(data)
	if mimeType == "" {
		return PreparedDocument{}, httperr.Field("file", "Envie um arquivo PDF, JPEG ou PNG válido.")
	}

	return PrepareDocumentWithMime(ctx, firmID, docID, title, mimeType, data)
}

// PrepareDocumentWithMime encrypts title and data with a fresh data key and stores the ciphertext.
func PrepareDocumentWithMime(ctx context.Context, firmID, docID int64, title, mimeType string, data []byte) (PreparedDocument, error) {
	if err := validateTitleAndSize(title, data); err != nil {
		return PreparedDocument{}, err
	}
	prep, encrypted, err := sealDocument(ctx, firmID, docID, strings.TrimSpace(title), mimeType, data)
	if err != nil {
		return PreparedDocument{}, err
	}
	if err := storage.Use(DiskName).Put(ctx, prep.StoragePath, encrypted); err != nil {
		return PreparedDocument{}, err
	}

	return prep, nil
}

func validateTitleAndSize(title string, data []byte) error {
	trimmed := strings.TrimSpace(title)
	if trimmed == "" || len([]rune(trimmed)) > 255 {
		return httperr.Field("title", "Informe um título válido com até 255 caracteres.")
	}
	if len(data) == 0 || len(data) > MaxDocumentBytes {
		return httperr.Field("file", "O documento deve ter até 10 MB.")
	}

	return nil
}

func sealDocument(ctx context.Context, firmID, docID int64, title, mimeType string, data []byte) (PreparedDocument, []byte, error) {
	appKeys, err := sealed.AppKeys(ctx)
	if err != nil {
		return PreparedDocument{}, nil, err
	}
	dataKey, err := sealed.NewDataKey()
	if err != nil {
		return PreparedDocument{}, nil, err
	}
	wrapped, err := sealed.WrapDataKey(appKeys, firmID, docID, &dataKey)
	if err != nil {
		return PreparedDocument{}, nil, err
	}

	return sealWithDataKey(&dataKey, firmID, docID, wrapped, title, mimeType, data)
}

func sealWithDataKey(dataKey *[32]byte, firmID, docID int64, wrapped, title, mimeType string, data []byte) (PreparedDocument, []byte, error) {
	titleEnv, err := sealed.SealFor(dataKey, firmID, docID, sealed.PurposeTitle, []byte(title))
	if err != nil {
		return PreparedDocument{}, nil, err
	}
	contentEnv, err := sealed.SealFor(dataKey, firmID, docID, sealed.PurposeContent, data)
	if err != nil {
		return PreparedDocument{}, nil, err
	}

	return buildPrepared(firmID, docID, titleEnv, wrapped, mimeType, data), contentEnv, nil
}

func buildPrepared(firmID, docID int64, titleEnv []byte, wrapped, mimeType string, data []byte) PreparedDocument {
	sum := sha256.Sum256(data)
	path := fmt.Sprintf("firms/%d/documents/%s.v1.enc", firmID, strings.ReplaceAll(uuid.NewString(), "-", ""))

	return PreparedDocument{
		ID:               docID,
		FirmID:           firmID,
		TitleEncrypted:   sealed.EncodeEnvelope(titleEnv),
		DataKeyEncrypted: wrapped,
		Disk:             DiskName,
		StoragePath:      path,
		MimeType:         mimeType,
		SizeBytes:        int64(len(data)),
		Sha256:           hex.EncodeToString(sum[:]),
	}
}

// PreparedVersion holds a newly encrypted version object written to storage.
type PreparedVersion struct {
	Disk             string
	StoragePath      string
	DataKeyEncrypted string
	MimeType         string
	SizeBytes        int64
	Sha256           string
}

// VerifyObjectIntegrity decrypts and verifies an object's size and SHA-256, returning false on tamper.
func VerifyObjectIntegrity(ctx context.Context, firmID, docID int64, disk, storagePath, wrappedKey string, expectedSize int64, expectedSha256 string) (bool, error) {
	if disk != DiskName && disk != FilingProofsDisk {
		return false, nil
	}
	encrypted, err := storage.Use(disk).GetWithLimit(ctx, storagePath, MaxCiphertextBytes)
	if err != nil {
		return false, nil
	}
	plain, err := decryptContent(ctx, firmID, docID, wrappedKey, encrypted)
	if err != nil || int64(len(plain)) != expectedSize {
		return false, nil
	}
	digest := sha256.Sum256(plain)

	return hex.EncodeToString(digest[:]) == expectedSha256, nil
}

// PrepareVersionBytes encrypts new version content under a fresh data key bound to (firmID, docID).
func PrepareVersionBytes(ctx context.Context, firmID, docID int64, mimeType string, data []byte) (PreparedVersion, error) {
	if len(data) == 0 || len(data) > MaxDocumentBytes {
		return PreparedVersion{}, httperr.Field("file", "O documento deve ter até 10 MB.")
	}
	dataKey, wrapped, err := newWrappedDataKey(ctx, firmID, docID)
	if err != nil {
		return PreparedVersion{}, err
	}
	contentEnv, err := sealed.SealFor(&dataKey, firmID, docID, sealed.PurposeContent, data)
	if err != nil {
		return PreparedVersion{}, err
	}
	prep := buildVersionPrepared(firmID, wrapped, mimeType, data)
	if err := storage.Use(DiskName).Put(ctx, prep.StoragePath, contentEnv); err != nil {
		return PreparedVersion{}, err
	}

	return prep, nil
}

// RewrapTitleForNewDataKey decrypts title under oldWrappedKey and re-encrypts it under newWrappedKey.
func RewrapTitleForNewDataKey(ctx context.Context, firmID, docID int64, oldWrappedKey, oldTitleEnc, newWrappedKey string) (string, error) {
	appKeys, err := sealed.AppKeys(ctx)
	if err != nil {
		return "", err
	}
	oldKey, _, err := sealed.UnwrapDataKey(appKeys, firmID, docID, oldWrappedKey)
	if err != nil {
		return "", err
	}
	newKey, _, err := sealed.UnwrapDataKey(appKeys, firmID, docID, newWrappedKey)
	if err != nil {
		return "", err
	}
	return reencryptTitleEnvelope(&oldKey, &newKey, firmID, docID, oldTitleEnc)
}

func reencryptTitleEnvelope(oldKey, newKey *[32]byte, firmID, docID int64, oldTitleEnc string) (string, error) {
	envelope, err := sealed.DecodeEnvelope(oldTitleEnc)
	if err != nil {
		return "", err
	}
	plain, err := sealed.OpenFor(oldKey, firmID, docID, sealed.PurposeTitle, envelope)
	if err != nil {
		return "", err
	}
	nextEnv, err := sealed.SealFor(newKey, firmID, docID, sealed.PurposeTitle, plain)

	return sealed.EncodeEnvelope(nextEnv), err
}

func newWrappedDataKey(ctx context.Context, firmID, docID int64) ([32]byte, string, error) {
	appKeys, err := sealed.AppKeys(ctx)
	if err != nil {
		return [32]byte{}, "", err
	}
	dataKey, err := sealed.NewDataKey()
	if err != nil {
		return [32]byte{}, "", err
	}
	wrapped, err := sealed.WrapDataKey(appKeys, firmID, docID, &dataKey)

	return dataKey, wrapped, err
}

func buildVersionPrepared(firmID int64, wrapped, mimeType string, data []byte) PreparedVersion {
	sum := sha256.Sum256(data)
	path := fmt.Sprintf("firms/%d/documents/%s.v1.enc", firmID, strings.ReplaceAll(uuid.NewString(), "-", ""))

	return PreparedVersion{
		Disk: DiskName, StoragePath: path, DataKeyEncrypted: wrapped,
		MimeType: mimeType, SizeBytes: int64(len(data)), Sha256: hex.EncodeToString(sum[:]),
	}
}

// RotateEncryptedFields delegates Vault column and wrapped-key rotation to support/sealed.
func RotateEncryptedFields(ctx context.Context) (int64, error) {
	results, err := sealed.Rotate(ctx, sealed.Options{})
	if err != nil {
		return 0, err
	}
	var total int64
	for _, r := range results {
		if strings.HasPrefix(r.Name, "vault_") {
			total += r.Rewritten
		}
	}

	return total, nil
}
