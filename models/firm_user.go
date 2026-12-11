package models

import "time"

// Membership statuses stored in firm_user.status.
const (
	MemberActive    = "ativo"
	MemberSuspended = "suspenso"
	MemberRemoved   = "removido"
)

// FirmUser is a user's membership in a firm, with one profile. Columns the
// database fills (profile_name and rate_band_id by trigger, status, revision)
// are tagged default so a create leaves them to the database.
type FirmUser struct {
	ID                     int64      `json:"id"`
	FirmID                 int64      `json:"firm_id"`
	UserID                 int64      `json:"user_id"`
	ProfileID              int64      `json:"profile_id"`
	ProfileName            string     `json:"profile_name" db:",default"`
	RateBandID             int64      `json:"rate_band_id" db:",default"`
	Active                 bool       `json:"active" db:",default"`
	Status                 string     `json:"status" db:",default"`
	Revision               int64      `json:"revision" db:",default"`
	SupervisionKind        *string    `json:"supervision_kind"`
	SupervisorMembershipID *int64     `json:"supervisor_membership_id"`
	RemovedAt              *time.Time `json:"removed_at"`
	SuspendedAt            *time.Time `json:"suspended_at"`
	SuspendedByUserID      *int64     `json:"suspended_by_user_id"`
	SuspensionReason       *string    `json:"suspension_reason"`
	LastAccessedAt         *time.Time `json:"last_accessed_at"`
	CreatedAt              time.Time  `json:"created_at"`
	UpdatedAt              time.Time  `json:"updated_at"`
}

// TableName is the membership table's real name.
func (FirmUser) TableName() string { return "firm_user" }
