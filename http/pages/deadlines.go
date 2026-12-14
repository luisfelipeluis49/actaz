package pages

import (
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
