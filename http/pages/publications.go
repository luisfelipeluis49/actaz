package pages

import (
	"time"

	"go.laravel.com/date"
	"go.laravel.com/pagination"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// PublicationRow is one publication of the inbox.
type PublicationRow struct {
	ID                int64      `json:"id"`
	Tribunal          string     `json:"tribunal"`
	CourtUnit         *string    `json:"court_unit"`
	CaseNumber        *string    `json:"case_number"`
	CommunicationType *string    `json:"communication_type"`
	AvailabilityDate  date.Date  `json:"availability_date"`
	PublicationDate   *date.Date `json:"publication_date"`
	Status            string     `json:"status"`
	MatchReason       *string    `json:"match_reason"`
	LegalCaseID       *int64     `json:"legal_case_id"`
	CaseTitle         *string    `json:"case_title"`
	SuggestedUserName *string    `json:"suggested_user_name"`
	Cancelled         bool       `json:"cancelled"`
	IsNew             bool       `json:"is_new"`
}

// PublicationFilterCount is the number a filter tab shows.
type PublicationFilterCount struct {
	Key   string `json:"key"`
	Count int    `json:"count"`
}

// PublicationFilters echoes the inbox's query string.
type PublicationFilters struct {
	Status string `json:"status"`
	Page   int    `json:"page"`
}

// Publications is the props of `Erp/Law/Publications/Index`.
type Publications struct {
	Firm           models.Firm                           `json:"firm"`
	Publications   *pagination.Paginator[PublicationRow] `json:"publications"`
	Filters        PublicationFilters                    `json:"filters"`
	Counts         []PublicationFilterCount              `json:"counts"`
	StaleTribunals []publications.StaleTribunal          `json:"stale_tribunals"`
	CanAudit       bool                                  `json:"can_audit"`
}

// Cadernos is the props of `Erp/Law/Publications/Cadernos`.
type Cadernos struct {
	Firm models.Firm         `json:"firm"`
	Runs []models.CadernoRun `json:"runs"`
}

// Component is the page file under resources/js/pages.
func (Cadernos) Component() string { return "Erp/Law/Publications/Cadernos" }

// Component is the page file under resources/js/pages.
func (Publications) Component() string { return "Erp/Law/Publications/Index" }

// PublicationLawyer is a recipient lawyer of a communication.
type PublicationLawyer struct {
	Name string  `json:"name"`
	OAB  *string `json:"oab"`
}

// PublicationView is a publication with its text as plain text.
type PublicationView struct {
	ID                     int64               `json:"id"`
	Source                 string              `json:"source"`
	SourceID               string              `json:"source_id"`
	SourceURL              *string             `json:"source_url"`
	Tribunal               string              `json:"tribunal"`
	CourtUnit              *string             `json:"court_unit"`
	CaseNumber             *string             `json:"case_number"`
	CourtRef               *string             `json:"court_ref"`
	CommunicationType      *string             `json:"communication_type"`
	DocumentType           *string             `json:"document_type"`
	ProceduralClass        *string             `json:"procedural_class"`
	Medium                 *string             `json:"medium"`
	AvailabilityDate       date.Date           `json:"availability_date"`
	PublicationDate        *date.Date          `json:"publication_date"`
	PublicationRuleVersion *string             `json:"publication_rule_version"`
	Status                 string              `json:"status"`
	MatchReason            *string             `json:"match_reason"`
	DismissedReason        *string             `json:"dismissed_reason"`
	Cancelled              bool                `json:"cancelled"`
	CancelledOn            *date.Date          `json:"cancelled_on"`
	CancellationReason     *string             `json:"cancellation_reason"`
	FirstSeenAt            time.Time           `json:"first_seen_at"`
	LastSeenAt             time.Time           `json:"last_seen_at"`
	Revisions              int64               `json:"revisions"`
	Text                   string              `json:"text"`
	Lawyers                []PublicationLawyer `json:"lawyers"`
}

// PublicationCase is a case the member may link.
type PublicationCase struct {
	ID         int64   `json:"id"`
	Title      string  `json:"title"`
	CaseNumber *string `json:"case_number"`
}

// LinkedDeadline is a deadline created from the publication.
type LinkedDeadline struct {
	ID            int64     `json:"id"`
	Title         string    `json:"title"`
	FatalDeadline date.Date `json:"fatal_deadline"`
	Completed     bool      `json:"completed"`
	Cancelled     bool      `json:"cancelled"`
}

// PublicationShow is the props of `Erp/Law/Publications/Show`.
type PublicationShow struct {
	Firm              models.Firm         `json:"firm"`
	Publication       PublicationView     `json:"publication"`
	LinkedCase        *PublicationCase    `json:"linked_case"`
	Cases             []PublicationCase   `json:"cases"`
	SuggestedUser     *team.MemberOption  `json:"suggested_user"`
	Deadlines         []LinkedDeadline    `json:"deadlines"`
	Members           []team.MemberOption `json:"members"`
	CanManage         bool                `json:"can_manage"`
	CanCreateDeadline bool                `json:"can_create_deadline"`
}

// Component is the page file under resources/js/pages.
func (PublicationShow) Component() string { return "Erp/Law/Publications/Show" }
