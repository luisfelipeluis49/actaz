package models

import (
	"time"

	"go.laravel.com/date"
)

// Proposal is a fee proposal version on an opportunity. Terms and Issuance are
// encrypted at rest and never serialized directly.
type Proposal struct {
	ID            int64      `json:"id"`
	FirmID        int64      `json:"firm_id"`
	OpportunityID int64      `json:"opportunity_id"`
	SeriesID      *int64     `json:"series_id"`
	Version       int32      `json:"version"`
	CreatedBy     int64      `json:"created_by"`
	Status        string     `json:"status"`
	Currency      string     `json:"currency"`
	Terms         string     `json:"-"`
	Issuance      *string    `json:"-"`
	SentOn        *date.Date `json:"sent_on"`
	ValidUntil    *date.Date `json:"valid_until"`
	ResolvedOn    *date.Date `json:"resolved_on"`
	CreatedAt     time.Time  `json:"created_at"`
}

// ProposalTemplate stores reusable encrypted proposal terms per firm.
type ProposalTemplate struct {
	ID           int64   `json:"id"`
	FirmID       int64   `json:"firm_id"`
	Name         string  `json:"name"`
	PracticeArea *string `json:"practice_area"`
	Currency     string  `json:"currency"`
	Defaults     string  `json:"-"`
}

// SeccionalFeeMinimum is an OAB seccional minimum fee entry configured by the firm.
type SeccionalFeeMinimum struct {
	ID           int64   `json:"id"`
	FirmID       int64   `json:"firm_id"`
	UF           string  `json:"uf"`
	Service      string  `json:"service"`
	PracticeArea *string `json:"practice_area"`
	MinimumCents int64   `json:"minimum_cents"`
	Currency     string  `json:"currency"`
}

// TableName is the real table name.
func (SeccionalFeeMinimum) TableName() string { return "seccional_fee_minimums" }

// ProposalEventKind identifies a proposal lifecycle event.
type ProposalEventKind string

// Proposal event kinds.
const (
	ProposalCreated   ProposalEventKind = "created"
	ProposalSent      ProposalEventKind = "sent"
	ProposalAccepted  ProposalEventKind = "accepted"
	ProposalRejected  ProposalEventKind = "rejected"
	ProposalExpired   ProposalEventKind = "expired"
	ProposalConfirmed ProposalEventKind = "confirmed"
)

// Action returns the activity_log action name for kind.
func (k ProposalEventKind) Action() string { return "proposal." + string(k) }
