package signing

import (
	"context"
	"crypto/subtle"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// Cancel cancels a pending, sent, or stale-sending request.
func Cancel(ctx context.Context, firmID, actorUserID, id, expectedRevision int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		row, err := lockRequest(ctx, firmID, id)
		if err != nil {
			return err
		}
		if err := checkRevision(row, expectedRevision); err != nil {
			return err
		}
		if ok, err := canCancelRow(ctx, firmID, id, row.Status); err != nil || !ok {
			if err != nil {
				return err
			}
			return conflictErr("Esta solicitação já foi encerrada.")
		}

		return applyCancelInTx(ctx, firmID, actorUserID, id, row.Status)
	})
}

func canCancelRow(ctx context.Context, firmID, id int64, status string) (bool, error) {
	if status == models.SignatureStatusPending || status == models.SignatureStatusSent {
		return true, nil
	}
	if status != models.SignatureStatusSending {
		return false, nil
	}
	cutoff := date.Now(ctx).UTC().Add(-StaleSendingMinutes * 60 * 1e9)

	return db.SelectOne[bool](ctx, `SELECT updated_at < ? FROM signature_requests
		WHERE firm_id = ? AND id = ?`, cutoff, firmID, id)
}

func applyCancelInTx(ctx context.Context, firmID, actorUserID, id int64, fromStatus string) error {
	now := date.Now(ctx).UTC()
	cancelled := models.SignatureStatusCancelled
	if _, err := db.Exec(ctx, `UPDATE signature_requests SET status = ?, cancelled_by_user_id = ?,
		cancelled_at = ?, revision = revision + 1, updated_at = ? WHERE firm_id = ? AND id = ?`,
		cancelled, actorUserID, now, now, firmID, id); err != nil {
		return err
	}
	if err := logEvent(ctx, firmID, id, "cancelada", &fromStatus, &cancelled, &actorUserID); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "signature.cancelled",
		SubjectType: SubjectType, SubjectID: &id, Metadata: map[string]any{"from_status": fromStatus},
	})

	return err
}

// Consult fetches the provider state for a sent request and applies any terminal transition.
func Consult(ctx context.Context, firmID, id int64, signer Signer) (string, error) {
	row, err := readRequest(ctx, firmID, id)
	if err != nil {
		return "", err
	}
	if row.Status != models.SignatureStatusSent || row.ProviderRef == nil {
		return row.Status, nil
	}
	state, err := signer.Fetch(ctx, *row.ProviderRef)
	if err != nil {
		return "", err
	}
	if state.Status == ProviderRefused {
		return finalizeRefused(ctx, firmID, id)
	}
	if state.Status == ProviderSigned {
		return finalizeSigned(ctx, firmID, id, state.SignedPDF)
	}
	return models.SignatureStatusSent, nil
}

func finalizeRefused(ctx context.Context, firmID, id int64) (string, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (string, error) {
		row, err := lockRequest(ctx, firmID, id)
		if err != nil || row.Status != models.SignatureStatusSent {
			return row.Status, err
		}
		now := date.Now(ctx).UTC()
		refused, sent := models.SignatureStatusRefused, models.SignatureStatusSent
		if _, err := db.Exec(ctx, `UPDATE signature_requests SET status = ?, revision = revision + 1, updated_at = ?
			WHERE firm_id = ? AND id = ?`, refused, now, firmID, id); err != nil {
			return "", err
		}
		return refused, logEvent(ctx, firmID, id, "recusada", &sent, &refused, nil)
	})
}

type signedOutcome struct {
	attached bool
	status   string
}

func finalizeSigned(ctx context.Context, firmID, id int64, pdfBytes []byte) (string, error) {
	pre, err := readRequest(ctx, firmID, id)
	if err != nil || pre.Status != models.SignatureStatusSent {
		return pre.Status, err
	}
	if pre.VaultDocumentID == nil {
		_ = markFailed(ctx, firmID, id, "documento_removido", nil)
		return models.SignatureStatusFailed, nil
	}
	if vault.SniffMime(pdfBytes) != PDFMime {
		_ = markFailed(ctx, firmID, id, "arquivo_invalido", nil)
		return models.SignatureStatusFailed, nil
	}

	return attachSignedVersion(ctx, firmID, id, *pre.VaultDocumentID, pdfBytes)
}

func attachSignedVersion(ctx context.Context, firmID, id, documentID int64, pdfBytes []byte) (string, error) {
	signedSHA := SHA256Hex(pdfBytes)
	prep, err := vault.PrepareVersionBytes(ctx, firmID, documentID, PDFMime, pdfBytes)
	if err != nil {
		return "", err
	}
	outcome, err := db.TransactionValue(ctx, func(ctx context.Context) (signedOutcome, error) {
		return attachSignedInTx(ctx, firmID, id, documentID, signedSHA, prep)
	})
	if err != nil || !outcome.attached {
		_ = vault.DiscardObject(ctx, prep.StoragePath)
		return outcome.status, err
	}

	return models.SignatureStatusSigned, nil
}

func attachSignedInTx(ctx context.Context, firmID, id, documentID int64, signedSHA string, prep vault.PreparedVersion) (signedOutcome, error) {
	row, err := lockRequest(ctx, firmID, id)
	if err != nil {
		return signedOutcome{}, err
	}
	if row.Status != models.SignatureStatusSent {
		return signedOutcome{status: row.Status}, nil
	}
	doc, err := lockDocumentForSigned(ctx, firmID, id, documentID, row)
	if doc == nil || err != nil {
		return signedOutcome{status: models.SignatureStatusFailed}, err
	}

	return commitSignedVersion(ctx, firmID, id, documentID, signedSHA, row, *doc, prep)
}

func lockDocumentForSigned(ctx context.Context, firmID, id, documentID int64, row requestRow) (*documentLock, error) {
	doc, err := lockDocument(ctx, firmID, documentID)
	if err != nil {
		return nil, err
	}
	if doc == nil {
		return nil, markFailedInTx(ctx, firmID, id, row.Status, "documento_removido", nil)
	}
	sendable, err := documentIsSendable(ctx, *doc)
	if err != nil {
		return nil, err
	}
	if !sendable || doc.LifecycleState != models.StateAprovado ||
		doc.CurrentVersionNumber != row.VaultVersionNumber || doc.SHA256 != row.PreSignSHA256 {
		return nil, markFailedInTx(ctx, firmID, id, row.Status, "documento_alterado", nil)
	}

	return doc, nil
}

func commitSignedVersion(ctx context.Context, firmID, id, documentID int64, signedSHA string, row requestRow, doc documentLock, prep vault.PreparedVersion) (signedOutcome, error) {
	newTitle, err := vault.RewrapTitleForNewDataKey(ctx, firmID, documentID, doc.DataKeyEncrypted, doc.TitleEncrypted, prep.DataKeyEncrypted)
	if err != nil {
		return signedOutcome{}, err
	}
	versionID, err := insertSignedVersion(ctx, firmID, documentID, doc.CurrentVersionNumber+1, row.SentByUserID, prep)
	if err != nil {
		return signedOutcome{}, err
	}
	if err := updateVaultDocSigned(ctx, firmID, documentID, doc.CurrentVersionNumber+1, doc.LifecycleState, newTitle, row.SentByUserID, prep); err != nil {
		return signedOutcome{}, err
	}

	return finishSignedRequest(ctx, firmID, id, documentID, versionID, signedSHA)
}

func insertSignedVersion(ctx context.Context, firmID, documentID int64, nextVer int32, actor *int64, prep vault.PreparedVersion) (int64, error) {
	now := date.Now(ctx).UTC()
	return db.SelectOne[int64](ctx, `INSERT INTO vault_document_versions (
		firm_id, document_id, version_number, disk, storage_path, data_key_encrypted,
		mime_type, size_bytes, sha256, uploaded_by_id, change_note_encrypted, created_at)
		VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?) RETURNING id`,
		firmID, documentID, nextVer, prep.Disk, prep.StoragePath, prep.DataKeyEncrypted,
		prep.MimeType, prep.SizeBytes, prep.Sha256, actor, now)
}

func updateVaultDocSigned(ctx context.Context, firmID, documentID int64, nextVer int32, fromState, newTitle string, actor *int64, prep vault.PreparedVersion) error {
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE vault_documents
		SET title_encrypted = ?, disk = ?, storage_path = ?, data_key_encrypted = ?,
			mime_type = ?, size_bytes = ?, sha256 = ?, current_version_number = ?,
			lifecycle_state = ?, transcript_encrypted = NULL, transcript_model = NULL,
			transcribed_at = NULL, last_integrity_check_at = NULL, last_integrity_status = NULL,
			revision = revision + 1, updated_at = ? WHERE firm_id = ? AND id = ?`,
		newTitle, prep.Disk, prep.StoragePath, prep.DataKeyEncrypted, prep.MimeType,
		prep.SizeBytes, prep.Sha256, nextVer, models.StateAssinado, now, firmID, documentID); err != nil {
		return err
	}
	return logSignedLifecycle(ctx, firmID, documentID, fromState, actor, now)
}

func logSignedLifecycle(ctx context.Context, firmID, documentID int64, fromState string, actor *int64, now time.Time) error {
	reasonEnc, err := crypt.EncryptString(ctx, SignedReason)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, `INSERT INTO vault_document_lifecycle_logs
		(firm_id, document_id, user_id, from_state, to_state, reason_encrypted, outside_platform_signed, created_at)
		VALUES (?, ?, ?, ?, ?, ?, FALSE, ?)`, firmID, documentID, actor, fromState, models.StateAssinado, reasonEnc, now)
	return err
}

func markRequestSigned(ctx context.Context, firmID, id, versionID int64, signedSHA string) error {
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE signature_requests SET status = ?, signed_sha256 = ?,
		signed_version_id = ?, signed_at = ?, revision = revision + 1, updated_at = ?
		WHERE firm_id = ? AND id = ?`, models.SignatureStatusSigned, signedSHA, versionID, now, now, firmID, id); err != nil {
		return err
	}
	_, err := db.Exec(ctx, `UPDATE signature_signers SET status = 'signed', signed_at = ?
		WHERE firm_id = ? AND request_id = ?`, now, firmID, id)
	return err
}

func finishSignedRequest(ctx context.Context, firmID, id, documentID, versionID int64, signedSHA string) (signedOutcome, error) {
	signed, sent := models.SignatureStatusSigned, models.SignatureStatusSent
	if err := markRequestSigned(ctx, firmID, id, versionID, signedSHA); err != nil {
		return signedOutcome{}, err
	}
	if err := logEvent(ctx, firmID, id, "assinada", &sent, &signed, nil); err != nil {
		return signedOutcome{}, err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, Action: "signature.signed", SubjectType: SubjectType, SubjectID: &id,
		Metadata: map[string]any{"document_id": documentID, "version_id": versionID},
	})
	return signedOutcome{attached: true, status: signed}, err
}

type callbackRow struct {
	ID                  int64
	FirmID              int64
	CallbackTokenSHA256 *string
}

func (c callbackRow) matches(secret string) bool {
	return c.CallbackTokenSHA256 != nil &&
		subtle.ConstantTimeCompare([]byte(*c.CallbackTokenSHA256), []byte(SHA256Hex([]byte(secret)))) == 1
}

// HandleCallback authenticates a provider webhook by providerRef and constant-time secret hash,
// then polls and applies the provider state. Unknown refs and bad secrets both return 404.
func HandleCallback(ctx context.Context, providerRef, secret string, signer Signer) error {
	row, err := db.SelectOne[callbackRow](ctx, `SELECT id, firm_id, callback_token_sha256
		FROM signature_requests WHERE provider_ref = ?`, providerRef)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}
	if err != nil {
		return err
	}
	if !row.matches(secret) {
		return httperr.NotFound()
	}
	_, err = Consult(ctx, row.FirmID, row.ID, signer)
	return err
}
