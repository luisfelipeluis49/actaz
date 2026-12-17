// Package finance implements core accounting, accounts, titles, and settlements.
package finance

import "context"

// Account is a firm bank or cash account with its current balance.
type Account struct {
	ID                   int64   `json:"id" db:"id"`
	Kind                 string  `json:"kind" db:"kind"`
	Name                 string  `json:"name" db:"name"`
	BankCode             *string `json:"bank_code" db:"bank_code"`
	Branch               *string `json:"branch" db:"branch"`
	AccountNumberLast4   *string `json:"account_number_last4" db:"account_number_last4"`
	AccountNumberPresent bool    `json:"account_number_present" db:"account_number_present"`
	Active               bool    `json:"active" db:"active"`
	OpeningBalanceCents  string  `json:"opening_balance_cents" db:"opening_balance_cents"`
	OpenedOn             string  `json:"opened_on" db:"opened_on"`
	BalanceCents         string  `json:"balance_cents" db:"balance_cents"`
}

// BookRow is one category/direction row of the cash book.
type BookRow struct {
	CategoryCode string `json:"category_code" db:"category_code"`
	CategoryName string `json:"category_name" db:"category_name"`
	Direction    string `json:"direction" db:"direction"`
	TotalCents   string `json:"total_cents" db:"total_cents"`
}

// NewAccount is the input for creating a finance account.
type NewAccount struct {
	Kind                string
	Name                string
	BankCode            *string
	Branch              *string
	AccountNumber       *string
	OpeningBalanceCents int64
	OpenedOn            string
	AuditUserID         int64
}

// NewTitle is the input for creating one or more finance titles.
type NewTitle struct {
	Kind             string
	CategoryID       int64
	DefaultAccountID *int64
	ContactID        *int64
	LegalCaseID      *int64
	Description      string
	DocumentNumber   *string
	IssuedOn         string
	DueOn            string
	CompetenceMonth  string
	AmountCents      int64
	Installments     int16
	CreatedBy        int64
	AuditUserID      int64
}

// NewSettlement is the input for settling a finance title.
type NewSettlement struct {
	AccountID      int64
	PrincipalCents int64
	AcrescimoCents int64
	DescontoCents  int64
	PaidOn         string
	CreatedBy      int64
	AuditUserID    int64
}

// ProviderSettlement identifies a payment-provider settlement.
type ProviderSettlement struct {
	Provider          string
	ProviderPaymentID string
	ChargeID          int64
	NetCents          int64
}

// ProviderSettlementOutcome is the result of settling a provider charge.
type ProviderSettlementOutcome struct {
	Settled                bool
	EntryID                int64
	RequiresReconciliation bool
	LateAfterCancellation  bool
}

// TitleHooks decouples finance title lifecycle from case_fees and payments.
type TitleHooks struct {
	OnSettle   func(ctx context.Context, firmID, titleID int64, paidOn string, membershipID, actorID int64) error
	OnReversal func(ctx context.Context, firmID, titleID int64, reversedOn string, membershipID, actorID int64) error
	OnCancel   func(ctx context.Context, firmID, titleID int64) error
}

var hooks TitleHooks

// RegisterTitleHooks registers lifecycle callbacks for title settlement, reversal, and cancellation.
func RegisterTitleHooks(h TitleHooks) {
	if h.OnSettle != nil {
		hooks.OnSettle = h.OnSettle
	}
	if h.OnReversal != nil {
		hooks.OnReversal = h.OnReversal
	}
	if h.OnCancel != nil {
		hooks.OnCancel = h.OnCancel
	}
}

// Category is one finance category of a firm.
type Category struct {
	ID     int64  `json:"id" db:"id"`
	Code   string `json:"code" db:"code"`
	Name   string `json:"name" db:"name"`
	Nature string `json:"nature" db:"nature"`
	Active bool   `json:"active" db:"active"`
}

// Entry is one ledger row as the finance page shows it.
type Entry struct {
	ID                      int64   `json:"id" db:"id"`
	AccountID               int64   `json:"account_id" db:"account_id"`
	AccountName             string  `json:"account_name" db:"account_name"`
	CategoryID              int64   `json:"category_id" db:"category_id"`
	CategoryName            string  `json:"category_name" db:"category_name"`
	Nature                  string  `json:"nature" db:"nature"`
	AmountCents             string  `json:"amount_cents" db:"amount_cents"`
	Direction               string  `json:"direction" db:"direction"`
	OccurredOn              string  `json:"occurred_on" db:"occurred_on"`
	CompetenceMonth         string  `json:"competence_month" db:"competence_month"`
	Description             string  `json:"description" db:"description"`
	ContactID               *int64  `json:"-" db:"contact_id"`
	LegalCaseID             *int64  `json:"-" db:"legal_case_id"`
	CaseReference           *string `json:"case_reference" db:"-"`
	ReversesEntryID         *int64  `json:"reverses_entry_id" db:"reverses_entry_id"`
	ReversalReason          *string `json:"reversal_reason" db:"reversal_reason"`
	ActiveTitleSettlementID *int64  `json:"active_title_settlement_id" db:"active_title_settlement_id"`
	TransferGroupID         *string `json:"transfer_group_id" db:"transfer_group_id"`
}

// NewEntry is the input of a manual ledger entry.
type NewEntry struct {
	AccountID       int64
	CategoryID      int64
	AmountCents     int64
	Direction       string
	OccurredOn      string
	CompetenceMonth string
	Description     string
	ContactID       *int64
	LegalCaseID     *int64
	CreatedBy       int64
	AuditUserID     int64
}

// NewTransfer is the input of a transfer between two accounts.
type NewTransfer struct {
	FromAccount     int64
	ToAccount       int64
	AmountCents     int64
	OccurredOn      string
	CompetenceMonth string
	Description     string
	CreatedBy       int64
	AuditUserID     int64
}

// ReverseText is the description and reason stored on a reversal.
type ReverseText struct {
	Reason      string
	Description string
}
