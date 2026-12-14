package vault

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"
)

// ExportedVaultDocument is the non-confidential Vault metadata included in a contact LGPD export package.
type ExportedVaultDocument struct {
	ID                       int64      `db:"id" json:"id"`
	Kind                     string     `db:"kind" json:"kind"`
	LifecycleState           string     `db:"lifecycle_state" json:"lifecycle_state"`
	CurrentVersionNumber     int32      `db:"current_version_number" json:"current_version_number"`
	DocumentOrigin           string     `db:"document_origin" json:"document_origin"`
	DigitizedAt              *date.Date `db:"digitized_at" json:"digitized_at"`
	DigitizationDocumentType *string    `db:"digitization_document_type" json:"digitization_document_type"`
	RetentionEndsOn          *date.Date `db:"retention_ends_on" json:"retention_ends_on"`
	Sha256                   string     `db:"sha256" json:"sha256"`
	CreatedAt                int64      `db:"created_at" json:"created_at"`
}

// ExportContactVaultDocuments returns non-confidential, unsealed Vault metadata for a contact's LGPD export.
func ExportContactVaultDocuments(ctx context.Context, firmID, contactID int64) ([]ExportedVaultDocument, error) {
	return db.Select[ExportedVaultDocument](ctx, `SELECT d.id, d.kind, d.lifecycle_state, d.current_version_number,
		d.document_origin, d.digitized_at, d.digitization_document_type, d.retention_ends_on, d.sha256,
		EXTRACT(EPOCH FROM d.created_at)::bigint AS created_at
		FROM vault_documents d
		LEFT JOIN legal_cases lc ON lc.firm_id = d.firm_id AND lc.id = d.legal_case_id
		WHERE d.firm_id = ? AND d.contact_id = ? AND d.erased_at IS NULL AND d.deleted_at IS NULL
		  AND d.confidentiality_level = 'normal'
		  AND (d.legal_case_id IS NULL OR (lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'))
		ORDER BY d.id ASC`, firmID, contactID)
}
