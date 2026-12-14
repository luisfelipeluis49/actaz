package vault

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/storage"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// NewDocument carries metadata for storing a new Vault document.
type NewDocument struct {
	Title               string
	Kind                string
	LegalCaseID         *int64
	ContactID           *int64
	UploadedByID        *int64
	RetentionObligation bool
	SourceFilingProofID *int64
	RecordUpload        bool
}

// ReserveDocumentID allocates a primary key from vault_documents_id_seq before writing to storage.
func ReserveDocumentID(ctx context.Context) (int64, error) {
	return db.SelectOne[int64](ctx, "SELECT nextval('vault_documents_id_seq')")
}

// StoreBytes sniffs PDF/JPEG/PNG and persists an encrypted Vault document.
func StoreBytes(ctx context.Context, firmID int64, in NewDocument, data []byte) (models.VaultDocument, error) {
	mimeType := SniffMime(data)
	if mimeType == "" {
		return models.VaultDocument{}, httperr.Field("file", "Envie um arquivo PDF, JPEG ou PNG válido.")
	}

	return storeBytesWithMime(ctx, firmID, in, data, mimeType)
}

// StoreAttachmentBytes sniffs multimodal attachment bytes and persists a Vault document.
func StoreAttachmentBytes(ctx context.Context, firmID int64, in NewDocument, data []byte, declaredMime string) (models.VaultDocument, error) {
	mimeType := SniffMultimodalMime(data, declaredMime)
	if mimeType == "" {
		return models.VaultDocument{}, httperr.Field(
			"attachments",
			"Formato de arquivo não suportado. Envie PDF, imagem (JPEG, PNG, WebP, HEIC) ou áudio (MP3, WAV, M4A, OGG, WebM).",
		)
	}

	return storeBytesWithMime(ctx, firmID, in, data, mimeType)
}

func storeBytesWithMime(ctx context.Context, firmID int64, in NewDocument, data []byte, mimeType string) (models.VaultDocument, error) {
	if !validKind(in.Kind) {
		return models.VaultDocument{}, httperr.Field("kind", "Selecione um tipo de documento válido.")
	}
	id, err := ReserveDocumentID(ctx)
	if err != nil {
		return models.VaultDocument{}, err
	}
	prep, err := PrepareDocumentWithMime(ctx, firmID, id, in.Title, mimeType, data)
	if err != nil {
		return models.VaultDocument{}, err
	}

	return commitPrepared(ctx, firmID, prep, in)
}

func commitPrepared(ctx context.Context, firmID int64, prep PreparedDocument, in NewDocument) (models.VaultDocument, error) {
	actualID, err := db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return InsertPrepared(ctx, prep, in, in.SourceFilingProofID)
	})
	if err != nil {
		_ = DiscardObject(ctx, prep.StoragePath)
		return models.VaultDocument{}, err
	}
	if actualID != prep.ID {
		_ = DiscardObject(ctx, prep.StoragePath)
	}

	return model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", actualID).First(ctx)
}

// InsertPrepared inserts a prepared document, its v1 row, and optional upload log inside the active transaction.
func InsertPrepared(ctx context.Context, prep PreparedDocument, in NewDocument, sourceProofID *int64) (int64, error) {
	id, err := insertDocRow(ctx, prep, in, sourceProofID)
	if err != nil {
		return 0, err
	}
	if id != 0 {
		return finishInsertPrepared(ctx, id, prep, in)
	}
	if sourceProofID != nil {
		return findIDByProof(ctx, prep.FirmID, *sourceProofID)
	}

	return 0, errors.New("vault: insert_prepared conflicted without source_filing_proof_id")
}

func insertDocRow(ctx context.Context, prep PreparedDocument, in NewDocument, sourceProofID *int64) (int64, error) {
	rows, err := db.Select[int64](ctx, `INSERT INTO vault_documents (
		id, firm_id, title_encrypted, kind, legal_case_id, contact_id, uploaded_by_id,
		retention_obligation, disk, storage_path, data_key_encrypted, mime_type, size_bytes, sha256, source_filing_proof_id
	) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING RETURNING id`,
		prep.ID, prep.FirmID, prep.TitleEncrypted, in.Kind, in.LegalCaseID, in.ContactID, in.UploadedByID,
		in.RetentionObligation, prep.Disk, prep.StoragePath, prep.DataKeyEncrypted, prep.MimeType, prep.SizeBytes, prep.Sha256, sourceProofID)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0], nil
}

func finishInsertPrepared(ctx context.Context, id int64, prep PreparedDocument, in NewDocument) (int64, error) {
	if err := insertInitialVersion(ctx, prep, in.UploadedByID); err != nil {
		return 0, err
	}
	if in.RecordUpload && in.UploadedByID != nil {
		if err := RecordAccess(ctx, prep.FirmID, id, *in.UploadedByID, "upload"); err != nil {
			return 0, err
		}
	}

	return id, nil
}

func findIDByProof(ctx context.Context, firmID, proofID int64) (int64, error) {
	return db.SelectOne[int64](ctx, "SELECT id FROM vault_documents WHERE firm_id = ? AND source_filing_proof_id = ?", firmID, proofID)
}

func insertInitialVersion(ctx context.Context, prep PreparedDocument, uploadedByID *int64) error {
	_, err := db.Exec(ctx, `INSERT INTO vault_document_versions (
		firm_id, document_id, version_number, disk, storage_path, data_key_encrypted, mime_type, size_bytes, sha256, uploaded_by_id
	) VALUES (?, ?, 1, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (firm_id, document_id, version_number) DO NOTHING`,
		prep.FirmID, prep.ID, prep.Disk, prep.StoragePath, prep.DataKeyEncrypted, prep.MimeType, prep.SizeBytes, prep.Sha256, uploadedByID)

	return err
}

// ByFilingProof returns the Vault document linked to proofID in firmID, if any.
func ByFilingProof(ctx context.Context, firmID, proofID int64) (*models.VaultDocument, error) {
	doc, err := model.Query[models.VaultDocument]().
		WhereEq("firm_id", firmID).WhereEq("source_filing_proof_id", proofID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}

	return &doc, nil
}

// DiscardObject removes a staged encrypted object from the vault disk.
func DiscardObject(ctx context.Context, path string) error {
	return storage.Use(DiskName).Delete(ctx, path)
}

// SoftDelete marks a non-retained Vault document deleted inside a transaction with FOR UPDATE.
func SoftDelete(ctx context.Context, userID int64, doc *models.VaultDocument) error {
	if doc.DeletedAt != nil {
		return httperr.NotFound()
	}
	if !doc.CanDelete() {
		return retentionRefusal()
	}
	now := date.Now(ctx).UTC()
	if err := db.Transaction(ctx, func(ctx context.Context) error { return softDeleteLocked(ctx, userID, doc, now) }); err != nil {
		return err
	}
	doc.DeletedAt, doc.UpdatedAt = &now, now

	return nil
}

func softDeleteLocked(ctx context.Context, userID int64, doc *models.VaultDocument, now time.Time) error {
	retained, err := lockRetentionCheck(ctx, doc.FirmID, doc.ID)
	if err != nil {
		return err
	}
	if retained {
		return retentionRefusal()
	}
	if err := ensureNoOpenSignatureRequest(ctx, doc.FirmID, doc.ID); err != nil {
		return err
	}

	return markDeletedAndPurgeRag(ctx, userID, doc, now)
}

func lockRetentionCheck(ctx context.Context, firmID, docID int64) (bool, error) {
	rows, err := db.Select[bool](ctx, `SELECT retention_obligation OR source_filing_proof_id IS NOT NULL OR kind = 'receipt'
		FROM vault_documents WHERE firm_id = ? AND id = ? AND deleted_at IS NULL FOR UPDATE`, firmID, docID)
	if err != nil {
		return false, err
	}
	if len(rows) == 0 {
		return false, httperr.NotFound()
	}

	return rows[0], nil
}

func markDeletedAndPurgeRag(ctx context.Context, userID int64, doc *models.VaultDocument, now time.Time) error {
	res, err := db.Exec(ctx, `UPDATE vault_documents SET deleted_at = ?, updated_at = ?
		WHERE firm_id = ? AND id = ? AND deleted_at IS NULL`, now, now, doc.FirmID, doc.ID)
	if err != nil {
		return err
	}
	if affected, err := res.RowsAffected(); err != nil || affected != 1 {
		return httperr.NotFound()
	}
	if _, err := db.Exec(ctx, "DELETE FROM rag_chunks WHERE firm_id = ? AND source_type = 'vault_document' AND source_id = ?", doc.FirmID, doc.ID); err != nil {
		return err
	}

	return RecordAccess(ctx, doc.FirmID, doc.ID, userID, "delete")
}

func ensureNoOpenSignatureRequest(ctx context.Context, firmID, docID int64) error {
	open, err := db.SelectOne[bool](ctx, `SELECT EXISTS(
		SELECT 1 FROM signature_requests WHERE firm_id = ? AND vault_document_id = ? AND status IN ('pending', 'sending', 'sent')
	)`, firmID, docID)
	if err != nil {
		return err
	}
	if open {
		return httperr.Field("document", "Este documento tem uma solicitação de assinatura em aberto. Cancele ou conclua a solicitação antes de alterá-lo.")
	}

	return nil
}

func retentionRefusal() error {
	return httperr.Field("document", "Este documento está sujeito a prazo legal de guarda e não pode ser removido antes do término.")
}

func validKind(kind string) bool {
	for _, k := range models.DocumentKinds {
		if k == kind {
			return true
		}
	}

	return false
}
