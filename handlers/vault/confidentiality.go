package vault

import (
	"context"
	"database/sql"
	"errors"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ConfidentialityForm validates updates to a Vault document's confidentiality level.
type ConfidentialityForm struct {
	ConfidentialityLevel string  `json:"confidentiality_level"`
	Reason               *string `json:"reason"`
}

// Authorize checks upload/manage permission before validation.
func (ConfidentialityForm) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.UploadVaultDocument())
}

// Rules validates confidentiality_level and optional reason length.
func (f *ConfidentialityForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ConfidentialityLevel, rule.Required, rule.In(models.LevelNormal, models.LevelConfidential, models.LevelSealed)),
		rule.Field(&f.Reason, rule.Max(500)),
	)
}

// UpdateConfidentiality updates a Vault document's confidentiality level with downgrade reason and audit log.
func UpdateConfidentiality(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.AccessVaultDocuments()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	doc, _, err := visibleDocumentOrNotFound(r, tenancy.FirmID(r), id)
	if err != nil {
		return web.Fail(err)
	}
	if err := auth.Authorize(r, policies.DeleteVaultDocument(&doc)); err != nil {
		return web.Fail(err)
	}

	return applyConfidentiality(r, &doc)
}

func applyConfidentiality(r *web.Request, doc *models.VaultDocument) *web.Response {
	form, err := r.Validate[ConfidentialityForm]()
	if err != nil {
		return web.Fail(err)
	}
	changed, err := persistConfidentiality(r, doc, form.ConfidentialityLevel, trimmedReason(form.Reason))
	if err != nil {
		return web.Fail(err)
	}
	if !changed {
		return web.Redirect(indexPath)
	}

	return web.Redirect(indexPath).With("status", "Confidencialidade do documento atualizada.")
}

func persistConfidentiality(r *web.Request, doc *models.VaultDocument, target string, reason *string) (bool, error) {
	userID := models.CurrentUser(r).ID

	return db.TransactionValue(r, func(ctx context.Context) (bool, error) {
		return updateLockedConfidentiality(ctx, doc.FirmID, doc.ID, userID, target, reason)
	})
}

func updateLockedConfidentiality(ctx context.Context, firmID, docID, userID int64, target string, reason *string) (bool, error) {
	currentLevel, err := db.SelectOne[string](ctx,
		"SELECT confidentiality_level FROM vault_documents WHERE firm_id = ? AND id = ? AND deleted_at IS NULL FOR UPDATE",
		firmID, docID)
	if errors.Is(err, sql.ErrNoRows) {
		return false, httperr.NotFound()
	}
	if err != nil || currentLevel == target {
		return false, err
	}
	if levelRank(target) < levelRank(currentLevel) && reason == nil {
		return false, httperr.Field("reason", "Informe o motivo para reduzir o nível de confidencialidade do documento.")
	}

	return true, writeConfidentialityChange(ctx, firmID, docID, userID, currentLevel, target, reason)
}

func writeConfidentialityChange(ctx context.Context, firmID, docID, userID int64, fromLevel, target string, reason *string) error {
	if _, err := db.Exec(ctx,
		"UPDATE vault_documents SET confidentiality_level = ?, updated_at = ? WHERE firm_id = ? AND id = ? AND deleted_at IS NULL",
		target, date.Now(ctx).UTC(), firmID, docID); err != nil {
		return err
	}
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: "vault_document.confidentiality_changed",
		SubjectType: "VaultDocument", SubjectID: &docID,
		Metadata: map[string]any{"from": fromLevel, "to": target, "reason": reason},
	})

	return err
}

func trimmedReason(raw *string) *string {
	if raw == nil {
		return nil
	}
	trimmed := strings.TrimSpace(*raw)
	if trimmed == "" {
		return nil
	}

	return &trimmed
}

func levelRank(level string) int {
	switch level {
	case models.LevelConfidential:
		return 1
	case models.LevelSealed:
		return 2
	default:
		return 0
	}
}
