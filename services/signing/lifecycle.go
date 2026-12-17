package signing

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
)

// PseudonymizeMemberIn replaces actor references with pseudonym in signature_requests and signature_events.
// Callers must run this inside a transaction with actaz.erasure = 'on'.
func PseudonymizeMemberIn(ctx context.Context, firmID, userID int64, pseudonym string) error {
	now := date.Now(ctx).UTC()
	stmts := []string{
		`UPDATE signature_requests SET created_by_user_id = NULL, updated_at = ? WHERE firm_id = ? AND created_by_user_id = ?`,
		`UPDATE signature_requests SET sent_by_user_id = NULL, updated_at = ? WHERE firm_id = ? AND sent_by_user_id = ?`,
		`UPDATE signature_requests SET cancelled_by_user_id = NULL, updated_at = ? WHERE firm_id = ? AND cancelled_by_user_id = ?`,
	}
	for _, stmt := range stmts {
		if _, err := db.Exec(ctx, stmt, now, firmID, userID); err != nil {
			return err
		}
	}
	_, err := db.Exec(ctx, `UPDATE signature_events SET actor_user_id = NULL, actor_pseudonym = ?
		WHERE firm_id = ? AND actor_user_id = ?`, pseudonym, firmID, userID)

	return err
}

// ScrubDocumentIn clears vault_document_id when a Vault document is erased.
func ScrubDocumentIn(ctx context.Context, firmID, documentID int64) error {
	now := date.Now(ctx).UTC()
	_, err := db.Exec(ctx, `UPDATE signature_requests SET vault_document_id = NULL, updated_at = ?
		WHERE firm_id = ? AND vault_document_id = ?`, now, firmID, documentID)

	return err
}

// ScrubContactIn scrubs signer PII and cuts contact_id on contact erasure.
func ScrubContactIn(ctx context.Context, firmID, contactID int64) error {
	scrubbed, err := crypt.EncryptString(ctx, ScrubbedPlaceholder)
	if err != nil {
		return err
	}
	now := date.Now(ctx).UTC()
	_, err = db.Exec(ctx, `UPDATE signature_signers
		SET name_encrypted = ?, email_encrypted = ?, contact_id = NULL, pii_scrubbed_at = COALESCE(pii_scrubbed_at, ?)
		WHERE firm_id = ? AND contact_id = ?`, scrubbed, scrubbed, now, firmID, contactID)

	return err
}

// MergeContactIn moves signer contact_id links from sourceID to targetID.
func MergeContactIn(ctx context.Context, firmID, sourceID, targetID int64) error {
	_, err := db.Exec(ctx, `UPDATE signature_signers SET contact_id = ? WHERE firm_id = ? AND contact_id = ?`,
		targetID, firmID, sourceID)

	return err
}

// ExportForContact returns signature metadata for a contact's LGPD export (never document content).
func ExportForContact(ctx context.Context, firmID, contactID int64) ([]ExportedSignature, error) {
	rows, err := db.Select[ExportedSignature](ctx, `SELECT request.status AS request_status,
		signer.status AS signer_status,
		to_char(signer.signed_at AT TIME ZONE 'America/Sao_Paulo', 'DD/MM/YYYY HH24:MI') AS signed_at
		FROM signature_signers AS signer
		JOIN signature_requests AS request ON request.firm_id = signer.firm_id AND request.id = signer.request_id
		WHERE signer.firm_id = ? AND signer.contact_id = ?
		ORDER BY request.id, signer.position`, firmID, contactID)
	if err != nil {
		return nil, err
	}
	if rows == nil {
		return []ExportedSignature{}, nil
	}

	return rows, nil
}
