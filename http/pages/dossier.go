package pages

import (
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
)

// Client is the case's client as the dossier shows it.
type Client struct {
	ID    int64   `json:"id"`
	Name  string  `json:"name"`
	Email *string `json:"email"`
	Phone *string `json:"phone"`
}

// DeadlineRow is a deadline of the case.
type DeadlineRow struct {
	ID                int64      `json:"id"`
	Title             string     `json:"title"`
	Kind              string     `json:"kind"`
	SoftDeadline      date.Date  `json:"soft_deadline"`
	FatalDeadline     date.Date  `json:"fatal_deadline"`
	CompletedAt       *time.Time `json:"completed_at"`
	CancelledAt       *time.Time `json:"cancelled_at"`
	PublicationReview *int64     `json:"publication_review_id"`
	PortalVisible     bool       `json:"portal_visible"`
}

// TaskRow is a task linked to the case.
type TaskRow struct {
	ID           int64      `json:"id"`
	Title        string     `json:"title"`
	Status       string     `json:"status"`
	Area         string     `json:"area"`
	DueOn        *date.Date `json:"due_on"`
	AssigneeName *string    `json:"assignee_name"`
}

// ActivityRow is an entry of the case's timeline: ids and field names only.
type ActivityRow struct {
	ID        int64          `json:"id"`
	Action    string         `json:"action"`
	UserName  *string        `json:"user_name"`
	Metadata  map[string]any `json:"metadata"`
	CreatedAt time.Time      `json:"created_at"`
}

// ViewLogRow is one view of a sealed case.
type ViewLogRow struct {
	UserName *string   `json:"user_name" db:"user_name"`
	Surface  string    `json:"surface" db:"surface"`
	ViewedAt time.Time `json:"viewed_at" db:"viewed_at"`
}

// AccessRow is one open of a confidential case.
type AccessRow struct {
	ID           int64     `json:"id" db:"id"`
	ResourceType string    `json:"resource_type" db:"resource_type"`
	ResourceID   int64     `json:"resource_id" db:"resource_id"`
	LegalCaseID  *int64    `json:"legal_case_id" db:"legal_case_id"`
	UserName     *string   `json:"user_name" db:"user_name"`
	Action       string    `json:"action" db:"action"`
	Purpose      *string   `json:"purpose" db:"purpose"`
	AccessedAt   time.Time `json:"accessed_at" db:"accessed_at"`
}

// MemberRow is a member on a sealed case's allow-list.
type MemberRow struct {
	UserID  int64     `json:"user_id" db:"user_id"`
	Name    string    `json:"name" db:"name"`
	AddedAt time.Time `json:"added_at" db:"added_at"`
}

// CredentialLabel is a vault entry's public label.
type CredentialLabel struct {
	ID         int64   `json:"id"`
	PortalName string  `json:"portal_name"`
	CourtRef   *string `json:"court_ref"`
}

// Confidentiality is the dossier's "Sigilo e credenciais" panel. Only built for
// a case the member may see.
type Confidentiality struct {
	IsSealed              bool              `json:"is_sealed"`
	ConfidentialityLevel  string            `json:"confidentiality_level"`
	StrictSeal            bool              `json:"strict_seal"`
	CanManageStrict       bool              `json:"can_manage_strict"`
	StrictNeedsMembership bool              `json:"strict_needs_membership"`
	Views                 []ViewLogRow      `json:"views"`
	ConfidentialViews     []AccessRow       `json:"confidential_views"`
	BreakGlassRequests    []any             `json:"break_glass_requests"`
	CanManageMembers      bool              `json:"can_manage_members"`
	Members               []MemberRow       `json:"members"`
	Candidates            []Person          `json:"candidates"`
	CanViewCredentials    bool              `json:"can_view_credentials"`
	CanManageCredentials  bool              `json:"can_manage_credentials"`
	Credentials           []CredentialLabel `json:"credentials"`
	SecrecyLiftedOn       *date.Date        `json:"secrecy_lifted_on"`
	CanLiftSecrecy        bool              `json:"can_lift_secrecy"`
	CanHandleErasure      bool              `json:"can_handle_erasure"`
	RetentionUntil        *date.Date        `json:"retention_until"`
}

// Dossier is the props of `Erp/Law/Cases/Show`. The sections owned by other
// modules (court events, stall periods, document requirements, process
// monitoring, portal publications, deadlines) stay empty until their module is
// ported.
type Dossier struct {
	Firm                 models.Firm               `json:"firm"`
	CanManagePortal      bool                      `json:"can_manage_portal"`
	PortalEnabled        bool                      `json:"portal_enabled"`
	PortalStatusSummary  *string                   `json:"portal_status_summary"`
	PortalPublications   []any                     `json:"portal_publications"`
	Confidentiality      Confidentiality           `json:"confidentiality"`
	CanManage            bool                      `json:"can_manage"`
	CanLogExpenses       bool                      `json:"can_log_expenses"`
	CanViewFees          bool                      `json:"can_view_fees"`
	CanValidateDocuments bool                      `json:"can_validate_documents"`
	AIValidationEnabled  bool                      `json:"ai_validation_enabled"`
	DocumentKinds        []ExpectedKindOption      `json:"document_expected_kinds"`
	DocumentRequirements []DocumentRequirementView `json:"document_requirements"`
	CaseContacts         []CaseContactOption       `json:"case_contacts"`
	CaseVaultDocuments   []CaseVaultOption         `json:"case_vault_documents"`
	PracticeAreas        []SelectOption            `json:"practice_areas"`
	LegalCase            CaseView                  `json:"legal_case"`
	Client               *Client                   `json:"client"`
	Responsible          *Person                   `json:"responsible"`
	Deadlines            []DeadlineRow             `json:"deadlines"`
	Tasks                []TaskRow                 `json:"tasks"`
	Activity             []ActivityRow             `json:"activity"`
	StallPeriods         *StallPeriods             `json:"stall_periods"`
	CourtEvents          CourtEventsSection        `json:"court_events"`
	ProcessMonitoring    ProcessMonitoringSection  `json:"process_monitoring"`
}

// Component is the page file under resources/js/pages.
func (Dossier) Component() string { return "Erp/Law/Cases/Show" }
