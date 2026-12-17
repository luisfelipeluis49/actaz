package pages

import (
	"time"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/userlifecycle"
	"github.com/luisfelipeluis49/actaz/support/sod"
)

// StampLayout is the wire form of an instant: UTC, with the fractional seconds
// only when there are any, as the Rust app prints a Timestamp.
const StampLayout = "2006-01-02T15:04:05.999999999Z"

// Stamp formats an optional instant for a page prop.
func Stamp(t *time.Time) *string {
	if t == nil {
		return nil
	}

	s := t.UTC().Format(StampLayout)

	return &s
}

// OabRegistrationRow is one OAB registration of a member.
type OabRegistrationRow struct {
	ID     int64  `json:"id"`
	Number string `json:"number"`
	State  string `json:"state"`
	Kind   string `json:"kind"`
	Active bool   `json:"active"`
}

// TeamMemberRow is one membership of the firm on the users page.
type TeamMemberRow struct {
	ID                     int64                `json:"id"`
	UserID                 int64                `json:"user_id"`
	Name                   string               `json:"name"`
	Email                  string               `json:"email"`
	ProfileID              int64                `json:"profile_id"`
	ProfileLabel           string               `json:"profile_label"`
	SupervisionKind        *string              `json:"supervision_kind"`
	SupervisorMembershipID *int64               `json:"supervisor_membership_id"`
	Active                 bool                 `json:"active"`
	Status                 string               `json:"status"`
	Removed                bool                 `json:"removed"`
	LastAccessedAt         *string              `json:"last_accessed_at"`
	InvitedAt              *string              `json:"invited_at"`
	InviteExpiresAt        *string              `json:"invite_expires_at"`
	SuspendedAt            *string              `json:"suspended_at"`
	SuspensionReason       *string              `json:"suspension_reason"`
	Revision               int64                `json:"revision"`
	OabRegistrations       []OabRegistrationRow `json:"oab_registrations"`
	PracticeAreas          []string             `json:"practice_areas"`
}

// ProfileRow is an access profile with the segregation-of-duties pairs it holds.
type ProfileRow struct {
	ID           int64          `json:"id"`
	Name         string         `json:"name"`
	LabelPT      string         `json:"label_pt"`
	Description  string         `json:"description"`
	SodConflicts []sod.Conflict `json:"sod_conflicts"`
}

// Users is the props of `Erp/Adm/Users`.
type Users struct {
	CurrentUserID         int64           `json:"current_user_id"`
	Firm                  models.Firm     `json:"firm"`
	Members               []TeamMemberRow `json:"members"`
	Profiles              []ProfileRow    `json:"profiles"`
	OabSections           []string        `json:"oab_sections"`
	CanManageDistribution bool            `json:"can_manage_distribution"`
	SodRules              []sod.Spec      `json:"sod_rules"`
	SodOverrides          []sod.Override  `json:"sod_overrides"`
}

// Component is the page path under resources/js/pages.
func (Users) Component() string { return "Erp/Adm/Users" }

// ReviewHistoryRow is one confirmed access review.
type ReviewHistoryRow struct {
	ID                  int64   `json:"id"`
	ReviewedByName      string  `json:"reviewed_by_name"`
	ReviewedAt          string  `json:"reviewed_at"`
	MemberCount         int32   `json:"member_count"`
	DormantCount        int32   `json:"dormant_count"`
	OverPrivilegedCount int32   `json:"over_privileged_count"`
	Notes               *string `json:"notes"`
}

// AccessReview is the props of `Erp/Adm/AccessReview`.
type AccessReview struct {
	Firm    models.Firm          `json:"firm"`
	Report  userlifecycle.Review `json:"report"`
	Reviews []ReviewHistoryRow   `json:"reviews"`
}

// Component is the page path under resources/js/pages.
func (AccessReview) Component() string { return "Erp/Adm/AccessReview" }

// AcceptInvite is the props of `Auth/AcceptInvite`.
type AcceptInvite struct {
	Token             string  `json:"token"`
	Valid             bool    `json:"valid"`
	FirmName          *string `json:"firm_name"`
	MaskedEmail       *string `json:"masked_email"`
	IsExistingUser    bool    `json:"is_existing_user"`
	LoggedInAsInvitee bool    `json:"logged_in_as_invitee"`
}

// Component is the page path under resources/js/pages.
func (AcceptInvite) Component() string { return "Auth/AcceptInvite" }
