package models

import "time"

// PermissionManagePortal gates client-portal management on the contact detail.
const PermissionManagePortal = "portal.gerir"

// PortalAccess tracks a contact's invitation and activation in the client portal.
type PortalAccess struct {
	ID                    int64      `json:"id"`
	FirmID                int64      `json:"firm_id"`
	ContactID             int64      `json:"contact_id"`
	Status                string     `json:"status" db:",default"`
	InvitedByID           *int64     `json:"invited_by_id"`
	InvitedAt             *time.Time `json:"invited_at"`
	ActivatedAt           *time.Time `json:"activated_at"`
	SuspendedAt           *time.Time `json:"suspended_at"`
	RevokedAt             *time.Time `json:"revoked_at"`
	LastLoginAt           *time.Time `json:"last_login_at"`
	LegalBasis            string     `json:"legal_basis" db:",default"`
	PrivacyNoticeVersion  *string    `json:"privacy_notice_version"`
	PrivacyAcknowledgedAt *time.Time `json:"privacy_acknowledged_at"`
	CreatedAt             *time.Time `json:"created_at"`
	UpdatedAt             *time.Time `json:"updated_at"`
}

// TableName is the real table name.
func (PortalAccess) TableName() string { return "portal_accesses" }
