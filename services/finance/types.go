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
