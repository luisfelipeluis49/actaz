package vault

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// IsVisibleTo enforces per-document confidentiality and sealed-case rules.
func IsVisibleTo(ctx context.Context, doc *models.VaultDocument) (bool, error) {
	viewer, ok := legalcase.ViewerOf(ctx)
	if !ok || doc.FirmID <= 0 || doc.FirmID != viewer.FirmID {
		return false, nil
	}
	if doc.LegalCaseID != nil {
		return visibleForCase(ctx, viewer, doc)
	}

	return visibleWithoutCase(ctx, viewer.UserID, doc), nil
}

func visibleForCase(ctx context.Context, viewer legalcase.Viewer, doc *models.VaultDocument) (bool, error) {
	if !viewer.CanViewCases {
		return false, nil
	}
	c, err := legalcase.FindVisible(ctx, *doc.LegalCaseID)
	if err != nil {
		return false, nil
	}
	if c.IsSealed || doc.ConfidentialityLevel == models.LevelSealed {
		return c.IsSealed || hasSealedAccess(ctx, viewer.UserID, doc), nil
	}
	if doc.ConfidentialityLevel == models.LevelNormal {
		return true, nil
	}
	if doc.ConfidentialityLevel == models.LevelConfidential {
		return hasConfidentialCaseAccess(ctx, viewer.UserID, c, doc)
	}

	return false, nil
}

func visibleWithoutCase(ctx context.Context, userID int64, doc *models.VaultDocument) bool {
	switch doc.ConfidentialityLevel {
	case models.LevelNormal:
		return true
	case models.LevelConfidential:
		return isUploader(userID, doc) || tenancy.Can(ctx, policies.PermissionConfidentialViewAll, policies.PermissionAllCasesView)
	case models.LevelSealed:
		return hasSealedAccess(ctx, userID, doc)
	default:
		return false
	}
}

func hasSealedAccess(ctx context.Context, userID int64, doc *models.VaultDocument) bool {
	return isUploader(userID, doc) || tenancy.Can(ctx, policies.PermissionAllCasesView, policies.PermissionSealedManage)
}

func hasConfidentialCaseAccess(ctx context.Context, userID int64, c *models.LegalCase, doc *models.VaultDocument) (bool, error) {
	if isUploader(userID, doc) || (c.ResponsibleUserID != nil && *c.ResponsibleUserID == userID) ||
		tenancy.Can(ctx, policies.PermissionConfidentialViewAll, policies.PermissionAllCasesView) {
		return true, nil
	}
	member, err := legalcase.IsMember(ctx, c.ID, userID)
	if err != nil || member {
		return member, err
	}

	return hasActiveBreakGlassGrant(ctx, doc.FirmID, c.ID, userID)
}

func hasActiveBreakGlassGrant(ctx context.Context, firmID, caseID, userID int64) (bool, error) {
	rows, err := db.Select[int64](ctx, `SELECT 1 FROM break_glass_requests
		WHERE firm_id = ? AND legal_case_id = ? AND requester_user_id = ?
		AND status = 'approved' AND expires_at IS NOT NULL AND expires_at > ? LIMIT 1`,
		firmID, caseID, userID, date.Now(ctx).UTC())

	return len(rows) > 0, err
}

func isUploader(userID int64, doc *models.VaultDocument) bool {
	return doc.UploadedByID != nil && *doc.UploadedByID == userID
}

// RecordAccess appends a row to vault_access_logs.
func RecordAccess(ctx context.Context, firmID, docID, userID int64, action string) error {
	_, err := db.Exec(ctx, "INSERT INTO vault_access_logs (firm_id, document_id, user_id, action) VALUES (?, ?, ?, ?)",
		firmID, docID, userID, action)

	return err
}

// RecordConfidentialAccess appends an audit entry to confidential_access_logs.
func RecordConfidentialAccess(ctx context.Context, firmID, docID int64, caseID *int64, userID int64, action string) error {
	_, err := db.Exec(ctx, `INSERT INTO confidential_access_logs
		(firm_id, resource_type, resource_id, legal_case_id, user_id, action, purpose, accessed_at)
		VALUES (?, 'vault_document', ?, ?, ?, ?, NULL, ?)`,
		firmID, docID, caseID, userID, action, date.Now(ctx).UTC())

	return err
}

type securityPolicyRow struct {
	DefaultLevel  string `db:"default_vault_confidentiality_level"`
	RequireReview bool   `db:"require_document_review"`
}

// SecurityDefaults reads the firm's default Vault confidentiality level and review flag.
func SecurityDefaults(ctx context.Context, firmID int64) (string, bool, error) {
	row, err := db.SelectOne[securityPolicyRow](ctx, `SELECT default_vault_confidentiality_level, require_document_review
		FROM firm_security_policies WHERE firm_id = ? LIMIT 1`, firmID)
	if errors.Is(err, sql.ErrNoRows) {
		return models.LevelNormal, false, nil
	}
	if err != nil {
		return models.LevelNormal, false, err
	}

	return row.DefaultLevel, row.RequireReview, nil
}
