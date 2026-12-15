package vault

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// PrepareFilingProof validates and encrypts a filing proof before the DB transaction.
func PrepareFilingProof(ctx context.Context, firmID int64, data []byte) (PreparedDocument, string, error) {
	mimeType, err := validateProofUpload(data)
	if err != nil {
		return PreparedDocument{}, "", err
	}
	docID, err := ReserveDocumentID(ctx)
	if err != nil {
		return PreparedDocument{}, "", err
	}
	prep, err := PrepareDocument(ctx, firmID, docID, "Comprovante de protocolo", data)
	if err != nil {
		return PreparedDocument{}, "", err
	}

	return prep, mimeType, nil
}

// StoreFilingProofInTx inserts the filing proof and linked Vault document inside an active transaction.
func StoreFilingProofInTx(ctx context.Context, deadline models.Deadline, legalCase models.LegalCase, actorID int64, prep PreparedDocument, protocolNumber, mimeType string, filedAt time.Time) (int64, error) {
	storedProto, err := sealStringIf(ctx, legalCase.IsSealed, protocolNumber)
	if err != nil {
		return 0, err
	}

	return insertProofAndDoc(ctx, deadline, legalCase, actorID, prep, storedProto, mimeType, filedAt)
}

// LatestProofFor returns the deadline's most recent filing proof, or nil when none exists.
func LatestProofFor(ctx context.Context, firmID, deadlineID int64) (*models.FilingProof, error) {
	proof, err := model.Query[models.FilingProof]().
		WhereEq("firm_id", firmID).WhereEq("deadline_id", deadlineID).
		OrderByDesc("id").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	return &proof, err
}

// AllProofsFor returns all filing proofs for a deadline, newest first.
func AllProofsFor(ctx context.Context, firmID, deadlineID int64) ([]models.FilingProof, error) {
	rows, err := model.Query[models.FilingProof]().
		WhereEq("firm_id", firmID).WhereEq("deadline_id", deadlineID).
		OrderByDesc("id").Get(ctx)
	if rows == nil {
		rows = []models.FilingProof{}
	}

	return rows, err
}

// FindProofForDeadline returns the proof on this deadline, or 404 for another deadline or firm.
func FindProofForDeadline(ctx context.Context, firmID, deadlineID, proofID int64) (models.FilingProof, error) {
	proof, err := model.Query[models.FilingProof]().
		WhereEq("firm_id", firmID).WhereEq("deadline_id", deadlineID).WhereEq("id", proofID).
		First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.FilingProof{}, httperr.NotFound()
	}

	return proof, err
}

// RecordProofReview records the double-check outcome and optional return reason.
func RecordProofReview(ctx context.Context, proof *models.FilingProof, status string, reviewerID int64, reason *string) error {
	storedReason := reason
	if reason != nil && proof.IsEncrypted {
		enc, err := crypt.EncryptString(ctx, *reason)
		if err != nil {
			return err
		}
		storedReason = &enc
	}

	return model.Update(ctx, proof, db.Values{
		"review_status":  status,
		"reviewed_by_id": reviewerID,
		"reviewed_at":    date.Now(ctx).UTC(),
		"return_reason":  storedReason,
	})
}
