package models

import "time"

// Filing proof upload limits and accepted MIME types.
const (
	ProofMaxKilobytes = 5 * 1024
)

// FilingProof is a deadline filing receipt (comprovante de protocolo, #29).
type FilingProof struct {
	ID                   int64      `json:"id"`
	FirmID               int64      `json:"firm_id"`
	DeadlineID           int64      `json:"deadline_id"`
	UploadedByID         *int64     `json:"uploaded_by_id"`
	ProtocolNumber       string     `json:"-"`
	FiledAt              time.Time  `json:"filed_at"`
	Disk                 string     `json:"-"`
	StoragePath          string     `json:"-"`
	Size                 int64      `json:"size"`
	Mime                 string     `json:"mime"`
	Sha256               string     `json:"sha256"`
	IsEncrypted          bool       `json:"is_encrypted" db:",default"`
	SourceCleanupPending bool       `json:"source_cleanup_pending" db:",default"`
	SourceCleanupDisk    *string    `json:"-"`
	SourceCleanupPath    *string    `json:"-"`
	ErasedAt             *time.Time `json:"-"`
	ReviewStatus         *string    `json:"review_status"`
	ReviewedByID         *int64     `json:"reviewed_by_id"`
	ReviewedAt           *time.Time `json:"reviewed_at"`
	ReturnReason         *string    `json:"-"`
	CreatedAt            time.Time  `json:"created_at"`
	UpdatedAt            time.Time  `json:"updated_at"`
}

// TableName is `filing_proofs`.
func (FilingProof) TableName() string { return "filing_proofs" }
