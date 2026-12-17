package signing

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type requestRow struct {
	Status             string
	Revision           int64
	VaultDocumentID    *int64
	VaultVersionNumber int32
	PreSignSHA256      string
	ProviderRef        *string
	SentByUserID       *int64
}

type documentLock struct {
	FirmID               int64
	CurrentVersionNumber int32
	LifecycleState       string
	ConfidentialityLevel string
	LegalCaseID          *int64
	SHA256               string
	MimeType             string
	TitleEncrypted       string
	DataKeyEncrypted     string
}

type signerSecretRow struct {
	NameEncrypted  string
	EmailEncrypted string
}

func checkRevision(row requestRow, expected int64) error {
	if row.Revision != expected {
		return conflictErr("Esta solicitação foi alterada em outra aba. Recarregue a página e tente novamente.")
	}

	return nil
}

func readRequest(ctx context.Context, firmID, id int64) (requestRow, error) {
	row, err := db.SelectOne[requestRow](ctx, `SELECT status, revision, vault_document_id, vault_version_number,
		pre_sign_sha256, provider_ref, sent_by_user_id
		FROM signature_requests WHERE firm_id = ? AND id = ?`, firmID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return requestRow{}, httperr.NotFound()
	}

	return row, err
}

func lockRequest(ctx context.Context, firmID, id int64) (requestRow, error) {
	row, err := db.SelectOne[requestRow](ctx, `SELECT status, revision, vault_document_id, vault_version_number,
		pre_sign_sha256, provider_ref, sent_by_user_id
		FROM signature_requests WHERE firm_id = ? AND id = ? FOR UPDATE`, firmID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return requestRow{}, httperr.NotFound()
	}

	return row, err
}

func lockDocument(ctx context.Context, firmID, docID int64) (*documentLock, error) {
	row, err := db.SelectOne[documentLock](ctx, `SELECT firm_id, current_version_number, lifecycle_state,
		confidentiality_level, legal_case_id, sha256, mime_type, title_encrypted, data_key_encrypted
		FROM vault_documents WHERE firm_id = ? AND id = ? AND deleted_at IS NULL AND erased_at IS NULL FOR UPDATE`,
		firmID, docID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}

	return &row, nil
}

func caseIsSealed(ctx context.Context, firmID, caseID int64) (bool, error) {
	sealed, err := db.SelectOne[bool](ctx, `SELECT is_sealed FROM legal_cases WHERE firm_id = ? AND id = ?`, firmID, caseID)
	if errors.Is(err, sql.ErrNoRows) {
		return true, nil
	}

	return sealed, err
}

func documentIsSendable(ctx context.Context, doc documentLock) (bool, error) {
	if doc.ConfidentialityLevel != models.LevelNormal {
		return false, nil
	}
	if doc.LegalCaseID != nil {
		sealed, err := caseIsSealed(ctx, doc.FirmID, *doc.LegalCaseID)
		if err != nil || sealed {
			return false, err
		}
	}

	return true, nil
}

func logEvent(ctx context.Context, firmID, requestID int64, action string, from, to *string, actorUserID *int64) error {
	now := date.Now(ctx).UTC()
	_, err := db.Exec(ctx, `INSERT INTO signature_events
		(firm_id, request_id, action, from_status, to_status, actor_user_id, created_at)
		VALUES (?, ?, ?, ?, ?, ?, ?)`,
		firmID, requestID, action, from, to, actorUserID, now)

	return err
}

func loadSigners(ctx context.Context, firmID, requestID int64) ([]OutboundSigner, error) {
	rows, err := db.Select[signerSecretRow](ctx, `SELECT name_encrypted, email_encrypted
		FROM signature_signers WHERE firm_id = ? AND request_id = ? ORDER BY position`, firmID, requestID)
	if err != nil {
		return nil, err
	}
	out := make([]OutboundSigner, 0, len(rows))
	for _, r := range rows {
		name, err := crypt.DecryptString(ctx, r.NameEncrypted)
		if err != nil {
			return nil, err
		}
		email, err := crypt.DecryptString(ctx, r.EmailEncrypted)
		if err != nil {
			return nil, err
		}
		out = append(out, OutboundSigner{Name: name, Email: email})
	}
	return out, nil
}
