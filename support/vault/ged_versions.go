package vault

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"net/http"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type lockedVersionDoc struct {
	Revision             int64  `db:"revision"`
	CurrentVersionNumber int32  `db:"current_version_number"`
	LifecycleState       string `db:"lifecycle_state"`
	RequiresReview       bool   `db:"requires_review"`
	ConfidentialityLevel string `db:"confidentiality_level"`
	TitleEncrypted       string `db:"title_encrypted"`
	DataKeyEncrypted     string `db:"data_key_encrypted"`
}

// UploadNewVersion encrypts a new file version and advances the Vault document atomically.
func UploadNewVersion(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, data []byte, changeNote *string) (models.VaultDocumentVersion, error) {
	mimeType := SniffMime(data)
	if mimeType == "" {
		return models.VaultDocumentVersion{}, httperr.Field("file", "Envie um arquivo PDF, JPEG ou PNG válido.")
	}
	prep, err := PrepareVersionBytes(ctx, firmID, docID, mimeType, data)
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}
	noteEnc, err := encryptOptionalText(ctx, changeNote)
	if err != nil {
		_ = DiscardObject(ctx, prep.StoragePath)
		return models.VaultDocumentVersion{}, err
	}

	return commitVersionInTx(ctx, firmID, docID, actorUserID, expectedRevision, prep, noteEnc, nil, "file")
}

// RestoreVersion creates a new version copying a previous non-erased version's verified bytes.
func RestoreVersion(ctx context.Context, firmID, docID, versionID, actorUserID, expectedRevision int64, changeNote *string) (models.VaultDocumentVersion, error) {
	target, err := model.Query[models.VaultDocumentVersion]().
		WhereEq("firm_id", firmID).WhereEq("document_id", docID).WhereEq("id", versionID).
		WhereNull("erased_at").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocumentVersion{}, httperr.NotFound()
	}
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}
	data, err := ReadVersionBytes(ctx, &target)
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}

	return prepareAndCommitRestore(ctx, firmID, docID, actorUserID, expectedRevision, target, data, changeNote)
}

func prepareAndCommitRestore(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, target models.VaultDocumentVersion, data []byte, changeNote *string) (models.VaultDocumentVersion, error) {
	prep, err := PrepareVersionBytes(ctx, firmID, docID, target.MimeType, data)
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}
	note := fmt.Sprintf("Restaurada a versão v%d", target.VersionNumber)
	if trimmed := trimOpt(changeNote); trimmed != nil {
		note = *trimmed
	}
	noteEnc, err := crypt.EncryptString(ctx, note)
	if err != nil {
		_ = DiscardObject(ctx, prep.StoragePath)
		return models.VaultDocumentVersion{}, err
	}

	return commitVersionInTx(ctx, firmID, docID, actorUserID, expectedRevision, prep, &noteEnc, &target.ID, "version")
}

func commitVersionInTx(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, prep PreparedVersion, noteEnc *string, restoredFrom *int64, field string) (models.VaultDocumentVersion, error) {
	var version models.VaultDocumentVersion
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var txErr error
		version, txErr = writeVersionLocked(ctx, firmID, docID, actorUserID, expectedRevision, prep, noteEnc, restoredFrom, field)
		return txErr
	})
	if err != nil {
		_ = DiscardObject(ctx, prep.StoragePath)
		return models.VaultDocumentVersion{}, err
	}

	return version, nil
}

func writeVersionLocked(ctx context.Context, firmID, docID, actorUserID, expectedRevision int64, prep PreparedVersion, noteEnc *string, restoredFrom *int64, field string) (models.VaultDocumentVersion, error) {
	doc, err := lockForVersion(ctx, firmID, docID, expectedRevision)
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}
	nextState, clearRetention, err := resolveVersionState(ctx, firmID, docID, actorUserID, doc.LifecycleState, doc.RequiresReview, field)
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}
	newTitle, err := RewrapTitleForNewDataKey(ctx, firmID, docID, doc.DataKeyEncrypted, doc.TitleEncrypted, prep.DataKeyEncrypted)
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}

	return persistVersionRows(ctx, firmID, docID, actorUserID, doc.CurrentVersionNumber+1, prep, newTitle, nextState, clearRetention, noteEnc, restoredFrom)
}

func lockForVersion(ctx context.Context, firmID, docID, expectedRevision int64) (lockedVersionDoc, error) {
	doc, err := db.SelectOne[lockedVersionDoc](ctx, `SELECT revision, current_version_number, lifecycle_state,
		requires_review, confidentiality_level, title_encrypted, data_key_encrypted
		FROM vault_documents WHERE firm_id = ? AND id = ? AND deleted_at IS NULL AND erased_at IS NULL FOR UPDATE`,
		firmID, docID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedVersionDoc{}, httperr.NotFound()
	}
	if err != nil {
		return lockedVersionDoc{}, err
	}
	if err := ensureNoOpenSignatureRequest(ctx, firmID, docID); err != nil {
		return lockedVersionDoc{}, err
	}
	if doc.Revision != expectedRevision {
		return lockedVersionDoc{}, &web.Error{Status: http.StatusConflict, Message: "Este documento foi atualizado em outra aba. Recarregue a página antes de enviar nova versão."}
	}

	return doc, nil
}

func resolveVersionState(ctx context.Context, firmID, docID, actorUserID int64, currentState string, docRequiresReview bool, field string) (string, bool, error) {
	switch currentState {
	case models.StateSolicitado, models.StateRascunho, models.StateEmRevisao:
		return currentState, false, nil
	case models.StateArquivado:
		return resolveArchivedVersionState(ctx, firmID, docID, actorUserID, docRequiresReview)
	default:
		return "", false, httperr.Field(field, "Não é possível enviar ou restaurar versão neste estado. Reabra o documento para rascunho por meio de uma transição registrada.")
	}
}

func resolveArchivedVersionState(ctx context.Context, firmID, docID, actorUserID int64, docRequiresReview bool) (string, bool, error) {
	_, firmRev, err := SecurityDefaults(ctx, firmID)
	if err != nil {
		return "", false, err
	}
	nextState, reason, clearRetention := models.StateArquivado, "Nova versão enviada.", false
	if docRequiresReview || firmRev {
		nextState, reason, clearRetention = models.StateRascunho, "Nova versão enviada; documento reaberto para revisão.", true
	}
	reasonEnc, err := crypt.EncryptString(ctx, reason)
	if err != nil {
		return "", false, err
	}
	_, err = db.Exec(ctx, `INSERT INTO vault_document_lifecycle_logs
		(firm_id, document_id, user_id, from_state, to_state, reason_encrypted) VALUES (?, ?, ?, 'arquivado', ?, ?)`,
		firmID, docID, actorUserID, nextState, reasonEnc)

	return nextState, clearRetention, err
}

func persistVersionRows(ctx context.Context, firmID, docID, actorUserID int64, nextVer int32, prep PreparedVersion, newTitle, nextState string, clearRetention bool, noteEnc *string, restoredFrom *int64) (models.VaultDocumentVersion, error) {
	versionID, err := db.SelectOne[int64](ctx, insertVersionSQL,
		firmID, docID, nextVer, prep.Disk, prep.StoragePath, prep.DataKeyEncrypted,
		prep.MimeType, prep.SizeBytes, prep.Sha256, actorUserID, noteEnc, restoredFrom)
	if err != nil {
		return models.VaultDocumentVersion{}, err
	}
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, updateDocForVersionSQL,
		newTitle, prep.Disk, prep.StoragePath, prep.DataKeyEncrypted, prep.MimeType, prep.SizeBytes, prep.Sha256,
		nextVer, nextState, clearRetention, nextState, actorUserID, now, firmID, docID); err != nil {
		return models.VaultDocumentVersion{}, err
	}
	if err := RecordAccess(ctx, firmID, docID, actorUserID, "upload"); err != nil {
		return models.VaultDocumentVersion{}, err
	}

	return model.Query[models.VaultDocumentVersion]().WhereEq("firm_id", firmID).WhereEq("id", versionID).First(ctx)
}

const insertVersionSQL = `INSERT INTO vault_document_versions
	(firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
	 mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted, restored_from_version_id)
	VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id`

const updateDocForVersionSQL = `UPDATE vault_documents SET
	title_encrypted = ?, disk = ?, storage_path = ?, data_key_encrypted = ?, mime_type = ?,
	size_bytes = ?, sha256 = ?, current_version_number = ?, lifecycle_state = ?::text,
	retention_ends_on = CASE WHEN ? THEN NULL ELSE retention_ends_on END,
	draft_author_id = CASE WHEN ?::text = 'rascunho' THEN ? ELSE draft_author_id END,
	transcript_encrypted = NULL, transcript_model = NULL, transcribed_at = NULL,
	last_integrity_check_at = NULL, last_integrity_status = NULL, revision = revision + 1, updated_at = ?
	WHERE firm_id = ? AND id = ?`

func encryptOptionalText(ctx context.Context, raw *string) (*string, error) {
	trimmed := trimOpt(raw)
	if trimmed == nil {
		return nil, nil
	}
	enc, err := crypt.EncryptString(ctx, *trimmed)

	return &enc, err
}
