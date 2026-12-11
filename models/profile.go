package models

import "time"

// Profile names the four access profiles (Administrator, AutonomousLawyer,
// SupervisedLawyer, Collaborator). Profiles are global, not per firm.
type Profile struct {
	ID          int64     `json:"id"`
	Name        string    `json:"name"`
	LabelPT     string    `json:"label_pt" db:"label_pt"`
	Description string    `json:"description"`
	CreatedAt   time.Time `json:"created_at"`
	UpdatedAt   time.Time `json:"updated_at"`
}

// Profile names, as stored in profiles.name and firm_user.profile_name.
const (
	ProfileAdministrator    = "Administrator"
	ProfileAutonomousLawyer = "AutonomousLawyer"
	ProfileSupervisedLawyer = "SupervisedLawyer"
	ProfileCollaborator     = "Collaborator"
)

// ProfilePermission grants one permission to one profile.
type ProfilePermission struct {
	ID           int64 `json:"id"`
	ProfileID    int64 `json:"profile_id"`
	PermissionID int64 `json:"permission_id"`
}

// TableName is the pivot table's real name.
func (ProfilePermission) TableName() string { return "profile_permission" }
