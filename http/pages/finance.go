package pages

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/finance"
)

// FinanceFiscal is the firm's fiscal profile shown on the finance page.
type FinanceFiscal struct {
	LegalForm          string `json:"legal_form" db:"legal_form"`
	TaxRegime          string `json:"tax_regime" db:"tax_regime"`
	RevenueRecognition string `json:"revenue_recognition" db:"revenue_recognition"`
}

// FinanceIndex is the props of `Erp/Finance/Index`.
type FinanceIndex struct {
	Firm                   models.Firm        `json:"firm"`
	Accounts               []finance.Account  `json:"accounts"`
	Categories             []finance.Category `json:"categories"`
	Entries                []finance.Entry    `json:"entries"`
	Fiscal                 FinanceFiscal      `json:"fiscal"`
	PersonalExpenseWarning bool               `json:"personal_expense_warning"`
	ClientFundOverdueCount int                `json:"client_fund_overdue_count"`
}

// Component is the page file under resources/js/pages.
func (FinanceIndex) Component() string { return "Erp/Finance/Index" }

// FinanceBookFilters echoes the month interval of the cash book.
type FinanceBookFilters struct {
	From  string `json:"from"`
	Until string `json:"until"`
}

// FinanceBook is the props of `Erp/Finance/Book`.
type FinanceBook struct {
	Firm          models.Firm        `json:"firm"`
	Filters       FinanceBookFilters `json:"filters"`
	Rows          []finance.BookRow  `json:"rows"`
	ReceiptsTotal string             `json:"receipts_total"`
	PaymentsTotal string             `json:"payments_total"`
	Recognition   string             `json:"recognition"`
}

// Component is the page file under resources/js/pages.
func (FinanceBook) Component() string { return "Erp/Finance/Book" }

// FinanceTitleTotals are the summed cents shown above the titles table.
type FinanceTitleTotals struct {
	OpenCents       string `json:"open_cents"`
	OverdueCents    string `json:"overdue_cents"`
	PaidPeriodCents string `json:"paid_period_cents"`
}

// FinanceTitles is the props of `Erp/Finance/Titles`.
type FinanceTitles struct {
	Firm           models.Firm               `json:"firm"`
	Kind           string                    `json:"kind"`
	Filters        any                       `json:"filters"`
	Accounts       []finance.Account         `json:"accounts"`
	Categories     []finance.Category        `json:"categories"`
	Titles         []finance.FinanceTitle    `json:"titles"`
	Settlements    []finance.TitleSettlement `json:"settlements"`
	ChargeSettings any                       `json:"charge_settings"`
	Reminders      []any                     `json:"reminders"`
	ChargePreviews []any                     `json:"charge_previews"`
	PreviewDate    string                    `json:"preview_date"`
	CollectionNote string                    `json:"collection_note"`
	Totals         FinanceTitleTotals        `json:"totals"`
}

// Component is the page file under resources/js/pages.
func (FinanceTitles) Component() string { return "Erp/Finance/Titles" }
