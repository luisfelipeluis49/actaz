package pages

import (
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// DeadlineListRow is one open deadline on the list.
type DeadlineListRow struct {
	ID             int64                  `json:"id"`
	Title          string                 `json:"title"`
	Kind           string                 `json:"kind"`
	LegalCaseID    int64                  `json:"legal_case_id"`
	CaseTitle      string                 `json:"case_title"`
	CaseNumber     *string                `json:"case_number"`
	AssigneeName   *string                `json:"assignee_name"`
	SoftDeadline   date.Date              `json:"soft_deadline"`
	FatalDeadline  date.Date              `json:"fatal_deadline"`
	Urgency        string                 `json:"urgency"`
	Calculation    *deadlines.Calculation `json:"calculation"`
	WorkflowStatus models.WorkflowStatus  `json:"workflow_status"`
}

// DeadlineCase is a case offered in the deadline form and filters.
type DeadlineCase struct {
	ID         int64   `json:"id"`
	Title      string  `json:"title"`
	CaseNumber *string `json:"case_number"`
	CourtRef   *string `json:"court_ref"`
	Status     string  `json:"status"`
}

// DeadlineFilters echoes the list's query string.
type DeadlineFilters struct {
	AssigneeID     *int64  `json:"assignee_id"`
	LegalCaseID    *int64  `json:"legal_case_id"`
	WorkflowStatus *string `json:"workflow_status"`
}

// ReviewRow is a pending recalculation proposal shown on the list (#25).
type ReviewRow struct {
	ID                    int64                  `json:"id"`
	DeadlineID            int64                  `json:"deadline_id"`
	DeadlineTitle         string                 `json:"deadline_title"`
	CaseLabel             string                 `json:"case_label"`
	PreviousFatalDeadline date.Date              `json:"previous_fatal_deadline"`
	ProposedFatalDeadline date.Date              `json:"proposed_fatal_deadline"`
	PreviousSoftDeadline  date.Date              `json:"previous_soft_deadline"`
	ProposedSoftDeadline  date.Date              `json:"proposed_soft_deadline"`
	Reason                string                 `json:"reason"`
	Calculation           *deadlines.Calculation `json:"calculation"`
}

// Deadlines is the props of `Erp/Law/Deadlines/Index`.
type Deadlines struct {
	Firm               models.Firm            `json:"firm"`
	Deadlines          []DeadlineListRow      `json:"deadlines"`
	Cases              []DeadlineCase         `json:"cases"`
	Members            []team.MemberOption    `json:"members"`
	Filters            DeadlineFilters        `json:"filters"`
	Today              date.Date              `json:"today"`
	CanManage          bool                   `json:"can_manage"`
	Reviews            []ReviewRow            `json:"reviews"`
	PublicationReviews []PublicationReviewRow `json:"publication_reviews"`
}

// Component is the page file under resources/js/pages.
func (Deadlines) Component() string { return "Erp/Law/Deadlines/Index" }

// DeadlineCreate is the props of `Erp/Law/Deadlines/Create`.
type DeadlineCreate struct {
	Firm    models.Firm          `json:"firm"`
	Cases   []DeadlineCase       `json:"cases"`
	Members []team.MemberOption  `json:"members"`
	Courts  []models.CourtOption `json:"courts"`
}

// Component is the page file under resources/js/pages.
func (DeadlineCreate) Component() string { return "Erp/Law/Deadlines/Create" }

// DeadlineDetail is the deadline shown on Erp/Law/Deadlines/Show.
type DeadlineDetail struct {
	ID                int64                  `json:"id"`
	Title             string                 `json:"title"`
	Kind              string                 `json:"kind"`
	SubstantiveNature *deadlines.Nature      `json:"substantive_nature"`
	LegalCaseID       int64                  `json:"legal_case_id"`
	CaseTitle         string                 `json:"case_title"`
	CaseNumber        *string                `json:"case_number"`
	AssigneeID        *int64                 `json:"assignee_id"`
	AssigneeName      *string                `json:"assignee_name"`
	SoftDeadline      date.Date              `json:"soft_deadline"`
	FatalDeadline     date.Date              `json:"fatal_deadline"`
	WorkflowStatus    models.WorkflowStatus  `json:"workflow_status"`
	CancelledOn       *date.Date             `json:"cancelled_on"`
	Calculation       *deadlines.Calculation `json:"calculation"`
}

// ProofRow is one filing proof on Erp/Law/Deadlines/Show.
type ProofRow struct {
	ID                 int64      `json:"id"`
	ProtocolNumber     string     `json:"protocol_number"`
	FiledAt            time.Time  `json:"filed_at"`
	UploadedByID       *int64     `json:"uploaded_by_id"`
	Size               int64      `json:"size"`
	Mime               string     `json:"mime"`
	Sha256             string     `json:"sha256"`
	ReviewStatus       *string    `json:"review_status"`
	ReviewedByID       *int64     `json:"reviewed_by_id"`
	ReviewedAt         *time.Time `json:"reviewed_at"`
	ReturnReason       *string    `json:"return_reason"`
	CreatedAt          time.Time  `json:"created_at"`
	UploadedByName     *string    `json:"uploaded_by_name"`
	ReviewedByName     *string    `json:"reviewed_by_name"`
	DownloadURL        string     `json:"download_url"`
	AfterFatalDeadline bool       `json:"after_fatal_deadline"`
}

// DeadlineAbilities describes the workflow actions offered to the current user.
type DeadlineAbilities struct {
	Assign  bool `json:"assign"`
	Start   bool `json:"start"`
	File    bool `json:"file"`
	Check   bool `json:"check"`
	IsFiler bool `json:"is_filer"`
}

// DeadlineShow is the props of `Erp/Law/Deadlines/Show`.
type DeadlineShow struct {
	Firm              models.Firm         `json:"firm"`
	Deadline          DeadlineDetail      `json:"deadline"`
	Proofs            []ProofRow          `json:"proofs"`
	Assignable        []team.MemberOption `json:"assignable"`
	Abilities         DeadlineAbilities   `json:"abilities"`
	Today             date.Date           `json:"today"`
	Warning           *string             `json:"warning"`
	MaxProofKilobytes int                 `json:"max_proof_kilobytes"`
}

// Component is the page file under resources/js/pages.
func (DeadlineShow) Component() string { return "Erp/Law/Deadlines/Show" }
