package vault

import (
	"context"
	"database/sql"
	"encoding/json"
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
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

type lockedDisposalReq struct {
	RequestedByID   *int64                  `db:"requested_by_id"`
	ReasonEncrypted crypt.Encrypted[string] `db:"reason_encrypted"`
	Status          string                  `db:"status"`
	Revision        int64                   `db:"revision"`
}

// ApproveDisposal enforces two-person SoD, writes an immutable disposal term, erases docs/versions, and deletes objects.
func ApproveDisposal(ctx context.Context, firmID, requestID, actorUserID, expectedRevision int64, decisionNote *string) (int64, error) {
	noteEnc, err := encryptOptionalText(ctx, decisionNote)
	if err != nil {
		return 0, err
	}
	today := date.Of(date.Now(ctx).In(zone.Location))
	termID, objects, err := runApproveDisposalTx(ctx, firmID, requestID, actorUserID, expectedRevision, noteEnc, today)
	if errors.Is(err, sod.ErrRefused) {
		return 0, logAndBuildDisposalSodErr(ctx, firmID, requestID, actorUserID)
	}
	if err == nil {
		DeleteStoredObjects(ctx, objects)
	}

	return termID, err
}

func runApproveDisposalTx(ctx context.Context, firmID, requestID, actorUserID, expectedRevision int64, noteEnc *string, today date.Date) (int64, []StoredObject, error) {
	var termID int64
	var objects []StoredObject
	err := db.Transaction(ctx, func(ctx context.Context) error {
		var txErr error
		termID, objects, txErr = approveDisposalInTx(ctx, firmID, requestID, actorUserID, expectedRevision, noteEnc, today)
		return txErr
	})

	return termID, objects, err
}

func logAndBuildDisposalSodErr(ctx context.Context, firmID, requestID, actorUserID int64) error {
	if logErr := sod.LogRefusal(ctx, firmID, actorUserID, sod.DisposalTwoPerson, "VaultDisposalRequest", requestID); logErr != nil {
		return logErr
	}

	return httperr.Field("sod", sod.DisposalTwoPerson.Refusal)
}

func approveDisposalInTx(ctx context.Context, firmID, requestID, actorUserID, expectedRevision int64, noteEnc *string, today date.Date) (int64, []StoredObject, error) {
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
		return 0, nil, err
	}
	req, err := lockPendingDisposalReq(ctx, firmID, requestID, expectedRevision)
	if err != nil {
		return 0, nil, err
	}
	if req.RequestedByID != nil && *req.RequestedByID == actorUserID {
		return 0, nil, sod.ErrRefused
	}
	docs, termItems, err := lockApprovedDisposalDocs(ctx, firmID, requestID, today)
	if err != nil {
		return 0, nil, err
	}

	return executeApprovedDisposal(ctx, firmID, requestID, actorUserID, req, noteEnc, docs, termItems)
}

func lockPendingDisposalReq(ctx context.Context, firmID, requestID, expectedRevision int64) (lockedDisposalReq, error) {
	req, err := db.SelectOne[lockedDisposalReq](ctx, `SELECT requested_by_id, reason_encrypted, status, revision
		FROM vault_disposal_requests WHERE firm_id = ? AND id = ? FOR UPDATE`, firmID, requestID)
	if errors.Is(err, sql.ErrNoRows) {
		return lockedDisposalReq{}, httperr.NotFound()
	}
	if err != nil {
		return lockedDisposalReq{}, err
	}
	if req.Revision != expectedRevision {
		return lockedDisposalReq{}, &web.Error{Status: http.StatusConflict, Message: "Esta solicitação foi atualizada em outra aba. Recarregue a página antes de decidir."}
	}
	if req.Status != "pending" {
		return lockedDisposalReq{}, &web.Error{Status: http.StatusConflict, Message: "Esta solicitação de eliminação já foi decidida."}
	}

	return req, nil
}

func lockApprovedDisposalDocs(ctx context.Context, firmID, requestID int64, today date.Date) ([]models.VaultDocument, []models.DisposalTermItem, error) {
	docIDs, err := db.Select[int64](ctx, "SELECT document_id FROM vault_disposal_request_items WHERE firm_id = ? AND disposal_request_id = ? ORDER BY document_id ASC", firmID, requestID)
	if err != nil {
		return nil, nil, err
	}
	docs := make([]models.VaultDocument, 0, len(docIDs))
	items := make([]models.DisposalTermItem, 0, len(docIDs))
	for _, docID := range docIDs {
		doc, item, err := lockAndVerifyDisposalItem(ctx, firmID, docID, today)
		if err != nil {
			return nil, nil, err
		}
		docs, items = append(docs, doc), append(items, item)
	}

	return docs, items, nil
}

func lockAndVerifyDisposalItem(ctx context.Context, firmID, docID int64, today date.Date) (models.VaultDocument, models.DisposalTermItem, error) {
	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", firmID).WhereEq("id", docID).WhereNull("erased_at").LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.VaultDocument{}, models.DisposalTermItem{}, httperr.Field("disposal", "Um dos documentos já foi eliminado.")
	}
	if err != nil {
		return models.VaultDocument{}, models.DisposalTermItem{}, err
	}
	if err := ensureDisposableItem(ctx, firmID, &doc, today); err != nil {
		return models.VaultDocument{}, models.DisposalTermItem{}, err
	}

	return doc, models.DisposalTermItem{DocumentID: doc.ID, Sha256: doc.Sha256, Kind: doc.Kind}, nil
}

func ensureDisposableItem(ctx context.Context, firmID int64, doc *models.VaultDocument, today date.Date) error {
	if doc.LifecycleState == models.StateDescartado {
		return httperr.Field("disposal", "Um dos documentos já está descartado.")
	}
	if blocker, err := disposalBlocker(ctx, firmID, doc, today); err != nil || blocker != nil {
		if err != nil {
			return err
		}
		return httperr.Field("disposal", *blocker)
	}

	return nil
}

func executeApprovedDisposal(ctx context.Context, firmID, requestID, actorUserID int64, req lockedDisposalReq, noteEnc *string, docs []models.VaultDocument, items []models.DisposalTermItem) (int64, []StoredObject, error) {
	termID, err := markApprovedAndInsertTerm(ctx, firmID, requestID, actorUserID, req, noteEnc, items)
	if err != nil {
		return 0, nil, err
	}
	objects, err := eraseDisposedDocs(ctx, firmID, actorUserID, termID, docs)
	if err != nil {
		return 0, nil, err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "vault_document.disposal_approved",
		SubjectType: "VaultDisposalTerm", SubjectID: &termID, Metadata: map[string]any{"request_id": requestID},
	})

	return termID, objects, err
}

func markApprovedAndInsertTerm(ctx context.Context, firmID, requestID, actorUserID int64, req lockedDisposalReq, noteEnc *string, items []models.DisposalTermItem) (int64, error) {
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE vault_disposal_requests SET status = 'approved', decided_by_id = ?,
		decided_at = ?, decision_note_encrypted = ?, revision = revision + 1, updated_at = ? WHERE firm_id = ? AND id = ?`,
		actorUserID, now, noteEnc, now, firmID, requestID); err != nil {
		return 0, err
	}

	return insertDisposalTerm(ctx, firmID, requestID, actorUserID, req, items)
}

func insertDisposalTerm(ctx context.Context, firmID, requestID, actorUserID int64, req lockedDisposalReq, items []models.DisposalTermItem) (int64, error) {
	reasonCopy, err := crypt.EncryptString(ctx, req.ReasonEncrypted.Value)
	if err != nil {
		return 0, err
	}
	itemsJSON, err := json.Marshal(items)
	if err != nil {
		return 0, err
	}

	return db.SelectOne[int64](ctx, `INSERT INTO vault_disposal_terms
		(firm_id, disposal_request_id, requested_by_id, approved_by_id, reason_encrypted, items_json)
		VALUES (?, ?, ?, ?, ?, ?) RETURNING id`, firmID, requestID, req.RequestedByID, actorUserID, reasonCopy, string(itemsJSON))
}

func eraseDisposedDocs(ctx context.Context, firmID, actorUserID, termID int64, docs []models.VaultDocument) ([]StoredObject, error) {
	logReason, err := crypt.EncryptString(ctx, fmt.Sprintf("Termo de eliminação #%d", termID))
	if err != nil {
		return nil, err
	}
	var allObjects []StoredObject
	for _, doc := range docs {
		objs, err := eraseOneDisposedDoc(ctx, firmID, actorUserID, logReason, doc)
		if err != nil {
			return nil, err
		}
		allObjects = append(allObjects, objs...)
	}

	return allObjects, nil
}

func eraseOneDisposedDoc(ctx context.Context, firmID, actorUserID int64, logReason string, doc models.VaultDocument) ([]StoredObject, error) {
	if err := clearDisposedDocRefs(ctx, firmID, actorUserID, logReason, doc); err != nil {
		return nil, err
	}
	if doc.SourceFilingProofID != nil {
		if err := scrubDisposedProof(ctx, firmID, *doc.SourceFilingProofID); err != nil {
			return nil, err
		}
	}

	return EraseDocumentAndVersions(ctx, firmID, doc.ID)
}

func clearDisposedDocRefs(ctx context.Context, firmID, actorUserID int64, logReason string, doc models.VaultDocument) error {
	now := date.Now(ctx).UTC()
	for _, step := range []struct {
		sql  string
		args []any
	}{
		{`INSERT INTO vault_document_lifecycle_logs (firm_id, document_id, user_id, from_state, to_state, reason_encrypted) VALUES (?, ?, ?, ?, 'descartado', ?)`, []any{firmID, doc.ID, actorUserID, doc.LifecycleState, logReason}},
		{`DELETE FROM rag_chunks WHERE firm_id = ? AND source_type = 'vault_document' AND source_id = ?`, []any{firmID, doc.ID}},
		{`UPDATE document_requirements SET vault_document_id = NULL, updated_at = ? WHERE firm_id = ? AND vault_document_id = ?`, []any{now, firmID, doc.ID}},
		{`UPDATE lgpd_governance_records SET ripd_vault_document_id = NULL, updated_at = ? WHERE firm_id = ? AND ripd_vault_document_id = ?`, []any{now, firmID, doc.ID}},
		{`UPDATE data_subject_requests SET export_vault_document_id = NULL, updated_at = ? WHERE firm_id = ? AND export_vault_document_id = ?`, []any{now, firmID, doc.ID}},
	} {
		if _, err := db.Exec(ctx, step.sql, step.args...); err != nil {
			return err
		}
	}

	return nil
}

func scrubDisposedProof(ctx context.Context, firmID, proofID int64) error {
	now := date.Now(ctx).UTC()
	_, err := db.Exec(ctx, `UPDATE filing_proofs SET erased_at = ?, protocol_number = '', return_reason = NULL,
		disk = 'vault', storage_path = 'erased/proofs/' || firm_id::text || '/' || id::text,
		size = 1, mime = 'application/pdf', sha256 = ?, is_encrypted = FALSE,
		source_cleanup_pending = FALSE, source_cleanup_disk = NULL, source_cleanup_path = NULL, updated_at = ?
		WHERE firm_id = ? AND id = ? AND erased_at IS NULL`, now, erasedSha256, now, firmID, proofID)

	return err
}

// RejectDisposal marks a pending disposal request as rejected under FOR UPDATE.
func RejectDisposal(ctx context.Context, firmID, requestID, actorUserID, expectedRevision int64, decisionNote *string) error {
	noteEnc, err := encryptOptionalText(ctx, decisionNote)
	if err != nil {
		return err
	}

	return db.Transaction(ctx, func(ctx context.Context) error {
		return rejectDisposalInTx(ctx, firmID, requestID, actorUserID, expectedRevision, noteEnc)
	})
}

func rejectDisposalInTx(ctx context.Context, firmID, requestID, actorUserID, expectedRevision int64, noteEnc *string) error {
	if _, err := lockPendingDisposalReq(ctx, firmID, requestID, expectedRevision); err != nil {
		return err
	}
	now := date.Now(ctx).UTC()
	if _, err := db.Exec(ctx, `UPDATE vault_disposal_requests SET status = 'rejected', decided_by_id = ?,
		decided_at = ?, decision_note_encrypted = ?, revision = revision + 1, updated_at = ? WHERE firm_id = ? AND id = ?`,
		actorUserID, now, noteEnc, now, firmID, requestID); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorUserID, Action: "vault_document.disposal_rejected",
		SubjectType: "VaultDisposalRequest", SubjectID: &requestID, Metadata: map[string]any{"permission": "documentos.descartar"},
	})

	return err
}
