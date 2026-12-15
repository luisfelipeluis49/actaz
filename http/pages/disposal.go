package pages

import (
	"time"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// DisposalRequestItemView is one document inside a pending or decided disposal request.
type DisposalRequestItemView struct {
	DocumentID int64  `json:"document_id" db:"document_id"`
	Sha256     string `json:"sha256" db:"sha256"`
}

// DisposalRequestView is one row of the disposal requests list.
type DisposalRequestView struct {
	ID              int64                     `json:"id"`
	Status          string                    `json:"status"`
	Reason          string                    `json:"reason"`
	RequestedByName *string                   `json:"requested_by_name"`
	DecidedByName   *string                   `json:"decided_by_name"`
	DecisionNote    *string                   `json:"decision_note"`
	DecidedAt       *time.Time                `json:"decided_at"`
	Revision        int64                     `json:"revision"`
	CanDecide       bool                      `json:"can_decide"`
	CreatedAt       time.Time                 `json:"created_at"`
	Items           []DisposalRequestItemView `json:"items"`
}

// DisposalTermView is one immutable disposal term entry.
type DisposalTermView struct {
	ID                int64                     `json:"id"`
	DisposalRequestID int64                     `json:"disposal_request_id"`
	RequestedByName   *string                   `json:"requested_by_name"`
	ApprovedByName    *string                   `json:"approved_by_name"`
	Reason            string                    `json:"reason"`
	Items             []models.DisposalTermItem `json:"items"`
	DisposedAt        time.Time                 `json:"disposed_at"`
}

// DocumentDisposal is the Inertia props of `Erp/Adm/DocumentDisposal`.
type DocumentDisposal struct {
	Firm         models.Firm                `json:"firm"`
	DueDocuments []vault.DueDocumentItem    `json:"due_documents"`
	Requests     []DisposalRequestView      `json:"requests"`
	Terms        []DisposalTermView         `json:"terms"`
	Policies     []vault.RetentionPolicyRow `json:"policies"`
}

// Component is the page path under resources/js/pages.
func (DocumentDisposal) Component() string { return "Erp/Adm/DocumentDisposal" }
