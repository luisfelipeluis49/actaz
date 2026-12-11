package models

import "time"

// LgpdGovernanceRecord is the firm's LGPD governance data (`lgpd_governance_records`);
// the public privacy notice reads the data protection officer from it.
type LgpdGovernanceRecord struct {
	ID               int64      `json:"id"`
	FirmID           int64      `json:"firm_id"`
	DPOName          *string    `json:"dpo_name" db:"dpo_name"`
	DPOEmail         *string    `json:"dpo_email" db:"dpo_email"`
	DPOPhone         *string    `json:"dpo_phone" db:"dpo_phone"`
	RipdVaultDocID   *int64     `json:"ripd_vault_document_id" db:"ripd_vault_document_id"`
	RipdVersion      *string    `json:"ripd_version"`
	RipdDate         *time.Time `json:"ripd_date"`
	LastReviewedOn   *time.Time `json:"last_reviewed_on"`
	ReviewedByUserID *int64     `json:"reviewed_by_user_id"`
	NotesEncrypted   *string    `json:"-"`
	Revision         int64      `json:"revision" db:",default"`
	CreatedAt        time.Time  `json:"created_at"`
	UpdatedAt        time.Time  `json:"updated_at"`
}
