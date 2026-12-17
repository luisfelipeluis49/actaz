package finance

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/zone"
)

// Today is the application's current date in Sao Paulo as YYYY-MM-DD.
func Today(ctx context.Context) string {
	return date.Now(ctx).In(zone.Location).Format("2006-01-02")
}

// FinanceTitle is one payable or receivable with its paid and outstanding totals.
type FinanceTitle struct {
	ID                    int64   `json:"id" db:"id"`
	Kind                  string  `json:"kind" db:"kind"`
	CategoryID            int64   `json:"category_id" db:"category_id"`
	CategoryName          string  `json:"category_name" db:"category_name"`
	DefaultAccountID      *int64  `json:"default_account_id" db:"default_account_id"`
	Description           string  `json:"description" db:"description"`
	DocumentNumber        *string `json:"document_number" db:"document_number"`
	IssuedOn              string  `json:"issued_on" db:"issued_on"`
	DueOn                 string  `json:"due_on" db:"due_on"`
	CompetenceMonth       string  `json:"competence_month" db:"competence_month"`
	AmountCents           string  `json:"amount_cents" db:"amount_cents"`
	PaidCents             string  `json:"paid_cents" db:"paid_cents"`
	OutstandingCents      string  `json:"outstanding_cents" db:"outstanding_cents"`
	Status                string  `json:"status" db:"status"`
	Overdue               bool    `json:"overdue" db:"overdue"`
	InstallmentIndex      *int16  `json:"installment_index" db:"installment_index"`
	InstallmentTotal      *int16  `json:"installment_total" db:"installment_total"`
	ContactID             *int64  `json:"-" db:"contact_id"`
	ContactName           *string `json:"contact_name" db:"contact_name"`
	ContactEmailAvailable bool    `json:"contact_email_available" db:"contact_email_available"`
	ContactPhoneAvailable bool    `json:"contact_phone_available" db:"contact_phone_available"`
	LegalCaseID           *int64  `json:"-" db:"legal_case_id"`
	CaseReference         *string `json:"case_reference" db:"case_reference"`
}

// TitleSettlement is one baixa of a title and the ledger entry it created.
type TitleSettlement struct {
	ID               int64  `json:"id" db:"id"`
	TitleID          int64  `json:"title_id" db:"title_id"`
	EntryID          int64  `json:"entry_id" db:"entry_id"`
	PrincipalCents   string `json:"principal_cents" db:"principal_cents"`
	AcrescimoCents   string `json:"acrescimo_cents" db:"acrescimo_cents"`
	DescontoCents    string `json:"desconto_cents" db:"desconto_cents"`
	EntryAmountCents string `json:"entry_amount_cents" db:"entry_amount_cents"`
	PaidOn           string `json:"paid_on" db:"paid_on"`
	Reversed         bool   `json:"reversed" db:"reversed"`
}

// TitleSettlements lists the settlements of every title of one kind, newest first.
func TitleSettlements(ctx context.Context, firmID int64, kind string) ([]TitleSettlement, error) {
	rows, err := db.Select[TitleSettlement](ctx, `SELECT s.id, s.title_id, s.entry_id, s.principal_cents::text AS principal_cents,
		s.acrescimo_cents::text AS acrescimo_cents, s.desconto_cents::text AS desconto_cents, e.amount_cents::text AS entry_amount_cents,
		s.paid_on::text AS paid_on, s.reversed_by_entry_id IS NOT NULL AS reversed
		FROM finance_title_settlements s JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
		JOIN finance_titles t ON t.firm_id = s.firm_id AND t.id = s.title_id
		WHERE s.firm_id = ? AND t.kind = ? ORDER BY s.paid_on DESC, s.id DESC`, firmID, kind)
	if rows == nil {
		rows = []TitleSettlement{}
	}

	return rows, err
}

// Titles lists the titles of one kind with decrypted descriptions; overdue uses the Sao Paulo date.
func Titles(ctx context.Context, firmID int64, kind string) ([]FinanceTitle, error) {
	rows, err := db.Select[FinanceTitle](ctx, titlesSQL, Today(ctx), firmID, kind)
	if err != nil {
		return nil, err
	}
	if rows == nil {
		rows = []FinanceTitle{}
	}
	for i := range rows {
		text, err := crypt.DecryptString(ctx, rows[i].Description)
		if err != nil {
			return nil, err
		}
		rows[i].Description = text
	}

	return rows, nil
}

const titlesSQL = `SELECT t.id, t.kind, t.category_id, c.name AS category_name, t.default_account_id, t.description,
	t.document_number, t.issued_on::text AS issued_on, t.due_on::text AS due_on, t.competence_month::text AS competence_month,
	t.amount_cents::text AS amount_cents, p.paid::text AS paid_cents, (t.amount_cents - p.paid)::text AS outstanding_cents,
	t.status, (t.due_on < ?::date AND t.status NOT IN ('quitado', 'cancelado')) AS overdue,
	t.installment_index, t.installment_total, l.contact_id, ct.name AS contact_name,
	(ct.email IS NOT NULL) AS contact_email_available, (ct.phone IS NOT NULL) AS contact_phone_available,
	l.legal_case_id, NULL::text AS case_reference
	FROM finance_titles t JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
	LEFT JOIN finance_title_links l ON l.firm_id = t.firm_id AND l.title_id = t.id
	LEFT JOIN contacts ct ON ct.firm_id = l.firm_id AND ct.id = l.contact_id
	CROSS JOIN LATERAL (SELECT COALESCE(sum(s.principal_cents), 0)::bigint AS paid FROM finance_title_settlements s
		WHERE s.firm_id = t.firm_id AND s.title_id = t.id AND s.reversed_by_entry_id IS NULL) p
	WHERE t.firm_id = ? AND t.kind = ? ORDER BY t.due_on, t.id`
