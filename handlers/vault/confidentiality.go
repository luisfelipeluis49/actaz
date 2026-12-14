package vault

import (
	"context"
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
	if doc.ConfidentialityLevel == form.ConfidentialityLevel {
		return web.Redirect(indexPath)
	}
	reason := trimmedReason(form.Reason)
	if levelRank(form.ConfidentialityLevel) < levelRank(doc.ConfidentialityLevel) && reason == nil {
		return web.Invalid("reason", "Informe o motivo para reduzir o nível de confidencialidade do documento.")
	}
	if err := persistConfidentiality(r, doc, form.ConfidentialityLevel, reason); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(indexPath).With("status", "Confidencialidade do documento atualizada.")
}

func persistConfidentiality(r *web.Request, doc *models.VaultDocument, target string, reason *string) error {
	userID := models.CurrentUser(r).ID

	return db.Transaction(r, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT id FROM vault_documents WHERE firm_id = ? AND id = ? FOR UPDATE", doc.FirmID, doc.ID); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "UPDATE vault_documents SET confidentiality_level = ?, updated_at = ? WHERE firm_id = ? AND id = ?",
			target, date.Now(ctx).UTC(), doc.FirmID, doc.ID); err != nil {
			return err
		}
		_, err := models.RecordActivity(ctx, models.Activity{
			FirmID: &doc.FirmID, UserID: &userID, Action: "vault_document.confidentiality_changed",
			SubjectType: "VaultDocument", SubjectID: &doc.ID,
			Metadata: map[string]any{"from": doc.ConfidentialityLevel, "to": target, "reason": reason},
		})
		return err
	})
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
