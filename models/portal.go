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

// IsLoginAllowed reports whether the contact's portal status permits sign-in.
func (p PortalAccess) IsLoginAllowed() bool {
	return p.Status == "convidado" || p.Status == "ativo"
}

// PortalLoginToken stores hashed magic-link and 6-digit OTP login challenges.
type PortalLoginToken struct {
	ID             int64      `json:"id"`
	FirmID         int64      `json:"firm_id"`
	ContactID      int64      `json:"contact_id"`
	EmailHash      string     `json:"-"`
	MagicTokenHash string     `json:"-"`
	OtpCodeHash    string     `json:"-"`
	AttemptCount   int32      `json:"attempt_count" db:",default"`
	ExpiresAt      time.Time  `json:"expires_at"`
	ConsumedAt     *time.Time `json:"consumed_at"`
	CreatedAt      time.Time  `json:"created_at"`
}

// TableName is the real table name.
func (PortalLoginToken) TableName() string { return "portal_login_tokens" }

// PortalSession tracks an active client-portal browser session.
type PortalSession struct {
	ID                 int64      `json:"id"`
	FirmID             int64      `json:"firm_id"`
	ContactID          int64      `json:"contact_id"`
	TokenHash          string     `json:"-"`
	IpAddressEncrypted *string    `json:"-"`
	UserAgentEncrypted *string    `json:"-"`
	LastActivityAt     time.Time  `json:"last_activity_at"`
	ExpiresAt          time.Time  `json:"expires_at"`
	RevokedAt          *time.Time `json:"revoked_at"`
	CreatedAt          time.Time  `json:"created_at"`
	UpdatedAt          time.Time  `json:"updated_at"`
}

// TableName is the real table name.
func (PortalSession) TableName() string { return "portal_sessions" }

// PortalAuditLog is the append-only audit log for client-portal actions.
type PortalAuditLog struct {
	ID                 int64     `json:"id"`
	FirmID             int64     `json:"firm_id"`
	ContactID          *int64    `json:"contact_id"`
	LegalCaseID        *int64    `json:"legal_case_id"`
	ActorUserID        *int64    `json:"actor_user_id"`
	Action             string    `json:"action"`
	IpAddressEncrypted *string   `json:"-"`
	UserAgentEncrypted *string   `json:"-"`
	Metadata           any       `json:"metadata"`
	CreatedAt          time.Time `json:"created_at"`
}

// TableName is the real table name.
func (PortalAuditLog) TableName() string { return "portal_audit_logs" }

// DocumentRequirement tracks a case document requested from a client.
type DocumentRequirement struct {
	ID                           int64      `json:"id"`
	FirmID                       int64      `json:"firm_id"`
	LegalCaseID                  int64      `json:"legal_case_id"`
	ContactID                    int64      `json:"contact_id"`
	LabelEncrypted               string     `json:"-"`
	ExpectedKind                 string     `json:"expected_kind"`
	Status                       string     `json:"status"`
	ManualValidation             bool       `json:"manual_validation"`
	VaultDocumentID              *int64     `json:"vault_document_id"`
	ReviewNotesEncrypted         *string    `json:"-"`
	PortalRequested              bool       `json:"portal_requested"`
	PortalInstructionEncrypted   *string    `json:"-"`
	PortalDueOn                  *time.Time `json:"portal_due_on"`
	PortalNotifiedAt             *time.Time `json:"portal_notified_at"`
	PortalClientMessageEncrypted *string    `json:"-"`
	CreatedAt                    time.Time  `json:"created_at"`
	UpdatedAt                    time.Time  `json:"updated_at"`
}

// TableName is the real table name.
func (DocumentRequirement) TableName() string { return "document_requirements" }
