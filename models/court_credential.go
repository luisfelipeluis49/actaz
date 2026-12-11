package models

import (
	"time"

	"go.laravel.com/crypt"
)

// CourtCredential is a court portal login (e-SAJ, PJe, eproc...) kept in the
// firm's vault (#28, ADR 0014). Login, password and notes are encrypted with
// APP_KEY and never serialized: the only way to read them is the reveal
// endpoint, which asks for the member's password and logs the reveal without
// the value. A credential linked to a sealed case follows that case's allow-list.
type CourtCredential struct {
	ID          int64   `json:"id"`
	FirmID      int64   `json:"firm_id"`
	LegalCaseID *int64  `json:"legal_case_id"`
	CourtRef    *string `json:"court_ref"` // J.TR, such as 8.26 for TJSP
	PortalName  string  `json:"portal_name"`
	CreatedByID *int64  `json:"created_by_id"`
	// HolderUserID is the member whose personal login this is (#105); the row is
	// deleted when that member leaves the firm. Nil for a firm login.
	HolderUserID *int64    `json:"holder_user_id"`
	CreatedAt    time.Time `json:"created_at"`
	UpdatedAt    time.Time `json:"updated_at"`

	Login    crypt.Encrypted[string]  `json:"-"`
	Password crypt.Encrypted[string]  `json:"-"`
	Notes    *crypt.Encrypted[string] `json:"-"`
}

// TableName is the plural table's real name.
func (CourtCredential) TableName() string { return "court_credentials" }
