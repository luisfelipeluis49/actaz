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
