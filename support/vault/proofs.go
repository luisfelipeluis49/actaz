package vault

import (
	"context"
	"database/sql"
	"encoding/hex"
	"errors"
	"net/http"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/storage"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// ErrProofErased is returned with HTTP 410 when reading an erased filing proof.
var ErrProofErased = &web.Error{Status: http.StatusGone, Message: "Documento eliminado pelo prazo de retenção."}

// StoreFilingProof stores a deadline filing proof in the Vault and links it.
func StoreFilingProof(ctx context.Context, deadline models.Deadline, legalCase models.LegalCase, actorID int64, data []byte, protocolNumber string, filedAt time.Time) (models.FilingProof, error) {
	mimeType, err := validateProofUpload(data)
	if err != nil {
		return models.FilingProof{}, err
	}
	storedProto, err := sealStringIf(ctx, legalCase.IsSealed, protocolNumber)
	if err != nil {
		return models.FilingProof{}, err
	}
	docID, err := ReserveDocumentID(ctx)
	if err != nil {
		return models.FilingProof{}, err
	}
	prep, err := PrepareDocument(ctx, deadline.FirmID, docID, "Comprovante de protocolo", data)
	if err != nil {
		return models.FilingProof{}, err
	}

	return commitFilingProof(ctx, deadline, legalCase, actorID, prep, storedProto, mimeType, filedAt)
}

func validateProofUpload(data []byte) (string, error) {
	mimeType := SniffMime(data)
	if mimeType == "" {
		return "", httperr.Field("proof", "Envie um arquivo PDF, JPG ou PNG.")
	}
	if len(data) == 0 || len(data) > models.ProofMaxKilobytes*1024 {
		return "", httperr.Field("proof", "O comprovante deve ter até 5 MB.")
	}

	return mimeType, nil
}

func sealStringIf(ctx context.Context, encrypt bool, value string) (string, error) {
	if !encrypt {
		return value, nil
	}

	return crypt.EncryptString(ctx, value)
}

func commitFilingProof(ctx context.Context, deadline models.Deadline, legalCase models.LegalCase, actorID int64, prep PreparedDocument, proto, mimeType string, filedAt time.Time) (models.FilingProof, error) {
	proofID, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return insertProofAndDoc(ctx, deadline, legalCase, actorID, prep, proto, mimeType, filedAt)
	})
	if err != nil {
		_ = DiscardObject(ctx, prep.StoragePath)
		return models.FilingProof{}, err
	}

	return model.Query[models.FilingProof]().WhereEq("firm_id", deadline.FirmID).WhereEq("id", proofID).First(ctx)
}

func insertProofAndDoc(ctx context.Context, deadline models.Deadline, legalCase models.LegalCase, actorID int64, prep PreparedDocument, proto, mimeType string, filedAt time.Time) (int64, error) {
	now := date.Now(ctx).UTC()
	proofID, err := db.SelectOne[int64](ctx, `INSERT INTO filing_proofs (
		firm_id, deadline_id, uploaded_by_id, protocol_number, filed_at, disk, storage_path,
		size, mime, sha256, is_encrypted, source_cleanup_pending, created_at, updated_at
	) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, FALSE, ?, ?) RETURNING id`,
		deadline.FirmID, deadline.ID, actorID, proto, filedAt, prep.Disk, prep.StoragePath,
		prep.SizeBytes, mimeType, prep.Sha256, legalCase.IsSealed, now, now)
	if err != nil {
		return 0, err
	}
	in := NewDocument{
		Title: "Comprovante de protocolo", Kind: "receipt", LegalCaseID: &legalCase.ID, ContactID: legalCase.ContactID,
		UploadedByID: &actorID, RetentionObligation: true, SourceFilingProofID: &proofID, RecordUpload: true,
	}
	_, err = InsertPrepared(ctx, prep, in, &proofID)

	return proofID, err
}

// ProofProtocolNumber returns the protocol number or the erasure tombstone text.
func ProofProtocolNumber(ctx context.Context, proof *models.FilingProof) (string, error) {
	if proof.ErasedAt != nil {
		return "Documento eliminado", nil
	}
	if proof.IsEncrypted {
		return crypt.DecryptString(ctx, proof.ProtocolNumber)
	}

	return proof.ProtocolNumber, nil
}

// ProofReturnReason returns the optional return reason or nil when erased.
func ProofReturnReason(ctx context.Context, proof *models.FilingProof) (*string, error) {
	if proof.ErasedAt != nil || proof.ReturnReason == nil {
		return nil, nil
	}
	if !proof.IsEncrypted {
		return proof.ReturnReason, nil
	}
	plain, err := crypt.DecryptString(ctx, *proof.ReturnReason)

	return &plain, err
}

// ProofContents reads and decrypts the bytes of a FilingProof.
func ProofContents(ctx context.Context, proof *models.FilingProof) ([]byte, error) {
	if proof.ErasedAt != nil {
		return nil, ErrProofErased
	}
	doc, err := ByFilingProof(ctx, proof.FirmID, proof.ID)
	if err != nil {
		return nil, err
	}
	if doc != nil {
		return verifiedDocProofBytes(ctx, doc, proof)
	}

	return readLegacyProofBytes(ctx, proof)
}

func verifiedDocProofBytes(ctx context.Context, doc *models.VaultDocument, proof *models.FilingProof) ([]byte, error) {
	data, err := Contents(ctx, doc)
	if err != nil {
		return nil, err
	}
	if !matchesProofDigest(proof, data) {
		return nil, errIntegrity
	}

	return data, nil
}

func readLegacyProofBytes(ctx context.Context, proof *models.FilingProof) ([]byte, error) {
	if proof.Disk != DiskName && proof.Disk != FilingProofsDisk {
		return nil, errIntegrity
	}
	stored, err := storage.Use(proof.Disk).GetWithLimit(ctx, proof.StoragePath, MaxCiphertextBytes)
	if err != nil {
		return nil, err
	}
	if !proof.IsEncrypted {
		return stored, nil
	}
	encoded, err := crypt.DecryptString(ctx, string(stored))
	if err != nil {
		return nil, err
	}

	return hex.DecodeString(encoded)
}

// MigrateOneProof performs one resumable legacy filing-proof migration under FOR UPDATE.
func MigrateOneProof(ctx context.Context, firmID, proofID int64) (bool, error) {
	needsCleanup, err := db.TransactionValue(ctx, func(ctx context.Context) (bool, error) {
		return migrateOneInTx(ctx, firmID, proofID)
	})
	if err != nil || !needsCleanup {
		return false, err
	}
	proof, err := model.Query[models.FilingProof]().WhereEq("firm_id", firmID).WhereEq("id", proofID).First(ctx)
	if err != nil {
		return false, err
	}

	return true, CompleteSourceCleanup(ctx, &proof)
}

func migrateOneInTx(ctx context.Context, firmID, proofID int64) (bool, error) {
	proof, err := lockProof(ctx, firmID, proofID)
	if err != nil {
		return false, err
	}
	if proof.ErasedAt != nil {
		return false, nil
	}
	existing, err := ByFilingProof(ctx, firmID, proofID)
	if err != nil {
		return false, err
	}
	if existing != nil {
		return handleExistingLink(ctx, &proof, existing)
	}

	return createAndLinkProofDoc(ctx, &proof)
}

func lockProof(ctx context.Context, firmID, proofID int64) (models.FilingProof, error) {
	proof, err := model.Query[models.FilingProof]().WhereEq("firm_id", firmID).WhereEq("id", proofID).LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.FilingProof{}, httperr.NotFound()
	}

	return proof, err
}

func handleExistingLink(ctx context.Context, proof *models.FilingProof, doc *models.VaultDocument) (bool, error) {
	data, err := Contents(ctx, doc)
	if err != nil {
		return false, err
	}
	if !matchesProofDigest(proof, data) {
		return false, errIntegrity
	}
	if proof.SourceCleanupPending {
		return true, nil
	}
	if proof.Disk == doc.Disk && proof.StoragePath == doc.StoragePath {
		return false, nil
	}

	return true, setCleanupPending(ctx, proof, doc)
}

func createAndLinkProofDoc(ctx context.Context, proof *models.FilingProof) (bool, error) {
	data, err := ProofContents(ctx, proof)
	if err != nil {
		return false, err
	}
	if !matchesProofDigest(proof, data) {
		return false, errIntegrity
	}

	return insertMigratedDoc(ctx, proof, data)
}

func insertMigratedDoc(ctx context.Context, proof *models.FilingProof, data []byte) (bool, error) {
	caseID, contactID, uploaderID, err := proofRelations(ctx, proof)
	if err != nil {
		return false, err
	}
	docID, err := ReserveDocumentID(ctx)
	if err != nil {
		return false, err
	}
	prep, err := PrepareDocument(ctx, proof.FirmID, docID, "Comprovante de protocolo", data)
	if err != nil {
		return false, err
	}

	return persistMigratedDoc(ctx, proof, prep, caseID, contactID, uploaderID)
}

func persistMigratedDoc(ctx context.Context, proof *models.FilingProof, prep PreparedDocument, caseID int64, contactID, uploaderID *int64) (bool, error) {
	in := NewDocument{
		Title: "Comprovante de protocolo", Kind: "receipt", LegalCaseID: &caseID, ContactID: contactID,
		UploadedByID: uploaderID, RetentionObligation: true, SourceFilingProofID: &proof.ID,
	}
	insertedID, err := InsertPrepared(ctx, prep, in, &proof.ID)
	if err != nil {
		_ = DiscardObject(ctx, prep.StoragePath)
		return false, err
	}
	return verifyAndMarkMigrated(ctx, proof, prep, insertedID)
}

func verifyAndMarkMigrated(ctx context.Context, proof *models.FilingProof, prep PreparedDocument, insertedID int64) (bool, error) {
	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", proof.FirmID).WhereEq("id", insertedID).First(ctx)
	if err != nil {
		return false, err
	}
	if targetBytes, err := Contents(ctx, &doc); err != nil || !matchesProofDigest(proof, targetBytes) {
		return false, errIntegrity
	}
	if insertedID != prep.ID {
		_ = DiscardObject(ctx, prep.StoragePath)
	}

	return true, setCleanupPending(ctx, proof, &doc)
}

func proofRelations(ctx context.Context, proof *models.FilingProof) (int64, *int64, *int64, error) {
	caseID, err := db.SelectOne[int64](ctx, "SELECT legal_case_id FROM deadlines WHERE firm_id = ? AND id = ?", proof.FirmID, proof.DeadlineID)
	if err != nil {
		return 0, nil, nil, httperr.NotFound()
	}
	contactID := nullableInt64(ctx, "SELECT contact_id FROM legal_cases WHERE firm_id = ? AND id = ?", proof.FirmID, caseID)
	var uploaderID *int64
	if proof.UploadedByID != nil {
		uploaderID = nullableInt64(ctx, "SELECT user_id FROM firm_user WHERE firm_id = ? AND user_id = ?", proof.FirmID, *proof.UploadedByID)
	}

	return caseID, contactID, uploaderID, nil
}

func nullableInt64(ctx context.Context, query string, args ...any) *int64 {
	rows, err := db.Select[*int64](ctx, query, args...)
	if err != nil || len(rows) == 0 {
		return nil
	}

	return rows[0]
}

func setCleanupPending(ctx context.Context, proof *models.FilingProof, doc *models.VaultDocument) error {
	_, err := db.Exec(ctx, `UPDATE filing_proofs
		SET disk = ?, storage_path = ?, source_cleanup_pending = TRUE, source_cleanup_disk = ?, source_cleanup_path = ?
		WHERE firm_id = ? AND id = ?`, doc.Disk, doc.StoragePath, proof.Disk, proof.StoragePath, proof.FirmID, proof.ID)

	return err
}
