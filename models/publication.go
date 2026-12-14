package models

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
)

// Publication statuses and match reasons (docs/domain/publications.md).
const (
	// PublicationMatched is linked to a firm case, by CNJ number or by hand.
	PublicationMatched = "matched"
	// PublicationUnmatched is kept because a member's OAB pair is a recipient,
	// but no firm case has its CNJ number.
	PublicationUnmatched = "unmatched"
	PublicationDismissed = "dismissed"
	// PublicationProcessed has a deadline created from it.
	PublicationProcessed = "processed"

	MatchCNJNumber = "cnj_number"
	MatchOAB       = "oab"
	MatchManual    = "manual"
)

// PublicationPending are the statuses still waiting for triage.
var PublicationPending = []string{PublicationMatched, PublicationUnmatched}

// The publication permissions.
const (
	PermissionPublicationsView   = "law.publications.view"
	PermissionPublicationsManage = "law.publications.manage"
	PermissionPublicationsAudit  = "law.publications.audit"
)

// Publication is a court communication captured for one firm (ADR 0013). The
// text, the payload, the CNJ number, the link and the hash are encrypted while
// the linked case is sealed (#28, Art. 189 CPC): read them through the
// publications package, never from the columns.
type Publication struct {
	ID                      int64                                `json:"id"`
	FirmID                  int64                                `json:"firm_id"`
	Source                  string                               `json:"source"`
	SourceID                string                               `json:"source_id"`
	SourceHash              *string                              `json:"source_hash"`
	SourceURL               *string                              `json:"source_url"`
	Tribunal                string                               `json:"tribunal"`
	CourtUnit               *string                              `json:"court_unit"`
	CourtUnitSourceID       *string                              `json:"court_unit_source_id"`
	CaseNumber              *string                              `json:"case_number"`
	CommunicationType       *string                              `json:"communication_type"`
	DocumentType            *string                              `json:"document_type"`
	ProceduralClass         *string                              `json:"procedural_class"`
	Medium                  *string                              `json:"medium"`
	AvailabilityDate        date.Date                            `json:"availability_date"`
	PublicationDate         *date.Date                           `json:"publication_date"`
	PublicationRuleVersion  *string                              `json:"publication_rule_version"`
	RawText                 string                               `json:"-"`
	RawPayload              db.JSON[map[string]any]              `json:"-"`
	ContentSHA256           string                               `json:"content_sha256" db:"content_sha256"`
	SealedContent           *crypt.Encrypted[PublicationContent] `json:"-" db:"sealed_content"`
	SourceActive            bool                                 `json:"source_active" db:",default"`
	CancelledOn             *date.Date                           `json:"cancelled_on"`
	CancellationReason      *string                              `json:"cancellation_reason"`
	LegalCaseID             *int64                               `json:"legal_case_id"`
	MatchReason             *string                              `json:"match_reason"`
	MatchedByUserID         *int64                               `json:"matched_by_user_id"`
	SuggestedUserID         *int64                               `json:"suggested_user_id"`
	Status                  string                               `json:"status"`
	DismissedReason         *string                              `json:"dismissed_reason"`
	SeenAt                  *time.Time                           `json:"seen_at"`
	FirstSeenAt             time.Time                            `json:"first_seen_at"`
	LastSeenAt              time.Time                            `json:"last_seen_at"`
	ContentPurgedAt         *time.Time                           `json:"content_purged_at"`
	PortalVisible           bool                                 `json:"portal_visible" db:",default"`
	PortalSummary           *crypt.Encrypted[string]             `json:"-" db:"portal_summary_encrypted"`
	PortalSummaryDraft      *crypt.Encrypted[string]             `json:"-" db:"portal_summary_draft_encrypted"`
	PortalSummaryApprovedBy *int64                               `json:"portal_summary_approved_by_id" db:"portal_summary_approved_by_id"`
	PortalSummaryApprovedAt *time.Time                           `json:"portal_summary_approved_at"`
	CreatedAt               time.Time                            `json:"created_at"`
	UpdatedAt               time.Time                            `json:"updated_at"`
}

// TableName is the plural table's real name.
func (Publication) TableName() string { return "publications" }

// IsCancelled tells whether the source withdrew the publication.
func (p Publication) IsCancelled() bool { return !p.SourceActive || p.CancelledOn != nil }

// IsPending tells whether the publication still waits for triage.
func (p Publication) IsPending() bool {
	for _, status := range PublicationPending {
		if p.Status == status {
			return true
		}
	}

	return false
}

// PublicationContent is what a sealed case's publication hides: the text, the
// source payload, the CNJ number, and the source's link and certificate hash
// (both can lead back to the case or the document).
type PublicationContent struct {
	RawText    string         `json:"raw_text"`
	RawPayload map[string]any `json:"raw_payload"`
	CaseNumber *string        `json:"case_number"`
	SourceURL  *string        `json:"source_url"`
	SourceHash *string        `json:"source_hash"`
}

// PublicationRevision is the previous payload, kept whenever the source content
// changes (append-only). Encrypted while the publication's case is sealed.
type PublicationRevision struct {
	ID            int64                            `json:"id"`
	FirmID        int64                            `json:"firm_id"`
	PublicationID int64                            `json:"publication_id"`
	RawPayload    db.JSON[map[string]any]          `json:"-"`
	ContentSHA256 string                           `json:"content_sha256" db:"content_sha256"`
	SealedPayload *crypt.Encrypted[map[string]any] `json:"-" db:"sealed_payload"`
	CreatedAt     time.Time                        `json:"created_at"`
	UpdatedAt     time.Time                        `json:"updated_at"`
}

// TableName is the plural table's real name.
func (PublicationRevision) TableName() string { return "publication_revisions" }

// PublicationDeadline links a publication to a deadline created from it (#91
// flags deadlines of cancelled publications through it).
type PublicationDeadline struct {
	ID            int64     `json:"id"`
	FirmID        int64     `json:"firm_id"`
	PublicationID int64     `json:"publication_id"`
	DeadlineID    int64     `json:"deadline_id"`
	CreatedByID   *int64    `json:"created_by_id"`
	CreatedAt     time.Time `json:"created_at"`
	UpdatedAt     time.Time `json:"updated_at"`
}

// TableName is the plural table's real name.
func (PublicationDeadline) TableName() string { return "publication_deadlines" }

// PublicationImportRun audits one source query of an import run.
type PublicationImportRun struct {
	ID           int64      `json:"id"`
	FirmID       int64      `json:"firm_id"`
	Source       string     `json:"source"`
	QueryKind    string     `json:"query_kind"`
	QueryKey     string     `json:"query_key"`
	DateFrom     date.Date  `json:"date_from"`
	DateTo       date.Date  `json:"date_to"`
	StartedAt    time.Time  `json:"started_at"`
	FinishedAt   *time.Time `json:"finished_at"`
	HTTPStatus   *int       `json:"http_status" db:"http_status"`
	Requests     int        `json:"requests" db:",default"`
	ItemsSeen    int        `json:"items_seen" db:",default"`
	ItemsKept    int        `json:"items_kept" db:",default"`
	ItemsNew     int        `json:"items_new" db:",default"`
	ItemsChanged int        `json:"items_changed" db:",default"`
	ItemsCancel  int        `json:"items_cancelled" db:"items_cancelled,default"`
	Error        *string    `json:"error"`
	CreatedAt    time.Time  `json:"created_at"`
	UpdatedAt    time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (PublicationImportRun) TableName() string { return "publication_import_runs" }
