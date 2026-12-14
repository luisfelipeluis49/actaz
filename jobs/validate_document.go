package jobs

import (
	"context"
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/docvalidation"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// ValidateDocumentRequirement runs multimodal AI validation for a queued requirement.
type ValidateDocumentRequirement struct {
	FirmID          int64  `json:"firm_id"`
	UserID          *int64 `json:"user_id"`
	RequirementID   int64  `json:"requirement_id"`
	VaultDocumentID int64  `json:"vault_document_id"`
}

// JobName sets the stable queue job name.
func (ValidateDocumentRequirement) JobName() string { return "document_validation.run" }

// JobOptions configures retries and timeout.
func (ValidateDocumentRequirement) JobOptions() queue.Options {
	return queue.Options{Tries: 1, Timeout: 2 * time.Minute}
}

// DispatchValidateDocument queues ValidateDocumentRequirement onto the application queue.
func DispatchValidateDocument(ctx context.Context, firmID int64, userID *int64, reqID, docID int64) error {
	_, err := queue.Dispatch(ctx, ValidateDocumentRequirement{
		FirmID: firmID, UserID: userID, RequirementID: reqID, VaultDocumentID: docID,
	})

	return err
}

// Handle loads the firm, user, requirement, and Vault document, then runs validation or falls back cleanly.
func (j ValidateDocumentRequirement) Handle(ctx context.Context) error {
	firm, ok, err := findFirmOrSkip(ctx, j.FirmID)
	if err != nil || !ok {
		return err
	}
	user, missingUser, err := loadJobUser(ctx, j.UserID)
	if err != nil {
		return err
	}
	if missingUser {
		return docvalidation.MarkMissingDocumentIfPending(ctx, j.FirmID, j.RequirementID, j.VaultDocumentID)
	}

	return j.runForFirmAndUser(ctx, &firm, user)
}

func (j ValidateDocumentRequirement) runForFirmAndUser(ctx context.Context, firm *models.Firm, user *models.User) error {
	req, err := model.Query[models.DocumentRequirement]().WhereEq("firm_id", j.FirmID).WhereEq("id", j.RequirementID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	doc, err := model.Query[models.VaultDocument]().WhereEq("firm_id", j.FirmID).WhereEq("id", j.VaultDocumentID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return docvalidation.MarkMissingDocumentIfPending(ctx, j.FirmID, j.RequirementID, j.VaultDocumentID)
	}
	if err != nil {
		return err
	}

	return j.executeWithProvider(ctx, firm, user, &req, &doc)
}

func (j ValidateDocumentRequirement) executeWithProvider(ctx context.Context, firm *models.Firm, user *models.User, req *models.DocumentRequirement, doc *models.VaultDocument) error {
	svc := services.From(ctx)
	if !docvalidation.EffectiveErpAIEnabled(svc.Settings.Gemini.IsConfigured(), firm) || svc.DocumentValidator == nil {
		return docvalidation.FallbackManualIfPending(ctx, j.UserID, req, j.VaultDocumentID)
	}
	today := date.Of(date.Now(ctx).In(zone.Location))

	return docvalidation.ExecuteValidation(ctx, svc.DocumentValidator, user, req, doc, today)
}

func findFirmOrSkip(ctx context.Context, firmID int64) (models.Firm, bool, error) {
	firm, err := model.Find[models.Firm](ctx, firmID)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Firm{}, false, nil
	}

	return firm, err == nil, err
}

func loadJobUser(ctx context.Context, userID *int64) (*models.User, bool, error) {
	if userID == nil {
		return nil, false, nil
	}
	u, err := model.Find[models.User](ctx, *userID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, true, nil
	}

	return &u, false, err
}
