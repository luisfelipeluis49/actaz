package vault

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
)

// EraseDocumentAndVersions erases a Vault document, all its versions, and related references inside an erasure transaction.
func EraseDocumentAndVersions(ctx context.Context, firmID, docID int64) ([]StoredObject, error) {
	prev, err := enableErasureSetting(ctx)
	if err != nil {
		return nil, err
	}
	docObj, err := lockDocumentObject(ctx, firmID, docID)
	if errors.Is(err, sql.ErrNoRows) {
		_ = restoreErasureSetting(ctx, prev)
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	objects, err := eraseLockedDocumentAndDeps(ctx, firmID, docID, docObj)
	_ = restoreErasureSetting(ctx, prev)

	return objects, err
}

func enableErasureSetting(ctx context.Context) (string, error) {
	prev, err := db.SelectOne[*string](ctx, "SELECT current_setting('actaz.erasure', true)")
	if err != nil {
		return "", err
	}
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
		return "", err
	}
	if prev == nil {
		return "", nil
	}

	return *prev, nil
}

func restoreErasureSetting(ctx context.Context, prev string) error {
	val := "off"
	if prev != "" {
		val = prev
	}
	_, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', ?, true)", val)

	return err
}

func lockDocumentObject(ctx context.Context, firmID, docID int64) (StoredObject, error) {
	return db.SelectOne[StoredObject](ctx,
		"SELECT disk, storage_path FROM vault_documents WHERE firm_id = ? AND id = ? AND erased_at IS NULL FOR UPDATE",
		firmID, docID)
}

func eraseLockedDocumentAndDeps(ctx context.Context, firmID, docID int64, docObj StoredObject) ([]StoredObject, error) {
	if err := scrubLinkedObligationsAndSignatures(ctx, firmID, docID); err != nil {
		return nil, err
	}
	verObjs, err := eraseAllVersions(ctx, firmID, docID)
	if err != nil {
		return nil, err
	}
	if err := eraseDocumentRowAndDrafts(ctx, firmID, docID); err != nil {
		return nil, err
	}

	return uniqueStoredObjects(docObj, verObjs), nil
}

func scrubLinkedObligationsAndSignatures(ctx context.Context, firmID, docID int64) error {
	scrubbed, err := crypt.EncryptString(ctx, "[removido]")
	if err != nil {
		return err
	}
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE document_obligations SET title_encrypted = ?, notes_encrypted = NULL,
		vault_document_id = NULL, updated_at = ? WHERE firm_id = ? AND vault_document_id = ?`,
		scrubbed, now, firmID, docID); err != nil {
		return err
	}
	_, err = db.Exec(ctx, "UPDATE signature_requests SET vault_document_id = NULL, updated_at = ? WHERE firm_id = ? AND vault_document_id = ?",
		now, firmID, docID)

	return err
}

func eraseAllVersions(ctx context.Context, firmID, docID int64) ([]StoredObject, error) {
	objs, err := db.Select[StoredObject](ctx,
		"SELECT disk, storage_path FROM vault_document_versions WHERE firm_id = ? AND document_id = ? AND erased_at IS NULL FOR UPDATE",
		firmID, docID)
	if err != nil || len(objs) == 0 {
		return objs, err
	}
	now := date.Now(ctx).UTC()
	_, err = db.Exec(ctx, `UPDATE vault_document_versions SET data_key_encrypted = '', change_note_encrypted = NULL,
		storage_path = 'erased/versions/' || firm_id::text || '/' || id::text, erased_at = ?
		WHERE firm_id = ? AND document_id = ? AND erased_at IS NULL`, now, firmID, docID)

	return objs, err
}

func eraseDocumentRowAndDrafts(ctx context.Context, firmID, docID int64) error {
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, eraseSingleDocSQL, now, now, now, firmID, docID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, `UPDATE document_generations SET values_encrypted = NULL, scrubbed_at = ?
		WHERE firm_id = ? AND vault_document_id = ? AND values_encrypted IS NOT NULL`, now, firmID, docID)

	return err
}

const eraseSingleDocSQL = `UPDATE vault_documents SET
	title_encrypted = '', data_key_encrypted = '', transcript_encrypted = NULL,
	digitized_by_name_encrypted = NULL, digitization_process_encrypted = NULL, legal_hold_reason_encrypted = NULL,
	lifecycle_state = 'descartado', deleted_at = COALESCE(deleted_at, ?), updated_at = ?, erased_at = ?
	WHERE firm_id = ? AND id = ? AND erased_at IS NULL`

func uniqueStoredObjects(docObj StoredObject, verObjs []StoredObject) []StoredObject {
	all := make([]StoredObject, 0, 1+len(verObjs))
	all = append(all, docObj)
	for _, vp := range verObjs {
		if vp.Path != docObj.Path {
			all = append(all, vp)
		}
	}

	return all
}
