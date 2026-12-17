// Package financebooks computes cash-book and accrual/cash-basis reports.
package financebooks

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// BasisRow is one month/direction aggregate on cash or accrual basis.
type BasisRow struct {
	Month      string `json:"month" db:"month"`
	Direction  string `json:"direction" db:"direction"`
	TotalCents string `json:"total_cents" db:"total_cents"`
}

// BooksReport is the books summary for a period.
type BooksReport struct {
	LegalForm    string            `json:"legal_form"`
	Recognition  string            `json:"recognition"`
	CashBook     []finance.BookRow `json:"cash_book"`
	CashBasis    []BasisRow        `json:"cash_basis"`
	AccrualBasis []BasisRow        `json:"accrual_basis"`
}

// Report computes the books report for a firm and month range (YYYY-MM).
func Report(ctx context.Context, firmID, _ int64, from, until string) (BooksReport, error) {
	legalForm, recognition, err := loadFirmFiscal(ctx, firmID)
	if err != nil {
		return BooksReport{}, err
	}
	cashBook, err := finance.Book(ctx, firmID, from, until)
	if err != nil {
		return BooksReport{}, err
	}
	cashBasis, accrualBasis, err := loadBasisPair(ctx, firmID, legalForm, from, until)
	if err != nil {
		return BooksReport{}, err
	}

	return BooksReport{
		LegalForm: legalForm, Recognition: recognition,
		CashBook: cashBook, CashBasis: cashBasis, AccrualBasis: accrualBasis,
	}, nil
}

func loadFirmFiscal(ctx context.Context, firmID int64) (string, string, error) {
	type fiscalRow struct {
		LegalForm   string `db:"legal_form"`
		Recognition string `db:"revenue_recognition"`
	}
	rows, err := db.Select[fiscalRow](ctx, "SELECT legal_form, revenue_recognition FROM firms WHERE id = ?", firmID)
	if err != nil {
		return "", "", err
	}
	if len(rows) == 0 {
		return "", "", httperr.NotFound()
	}

	return rows[0].LegalForm, rows[0].Recognition, nil
}

func loadBasisPair(ctx context.Context, firmID int64, legalForm, from, until string) ([]BasisRow, []BasisRow, error) {
	if legalForm == "autonomo_pf" {
		return []BasisRow{}, []BasisRow{}, nil
	}
	cash, err := loadCashBasis(ctx, firmID, from, until)
	if err != nil {
		return nil, nil, err
	}
	accrual, err := loadAccrualBasis(ctx, firmID, from, until)

	return cash, accrual, err
}

func loadCashBasis(ctx context.Context, firmID int64, from, until string) ([]BasisRow, error) {
	rows, err := db.Select[BasisRow](ctx, `SELECT to_char(e.occurred_on,'YYYY-MM') AS month, e.direction, sum(e.amount_cents)::text AS total_cents
		FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
		WHERE e.firm_id = ? AND e.occurred_on >= (? || '-01')::date AND e.occurred_on < ((? || '-01')::date + interval '1 month')
		  AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal') GROUP BY 1, 2 ORDER BY 1, 2`, firmID, from, until)
	if rows == nil {
		rows = []BasisRow{}
	}

	return rows, err
}

func loadAccrualBasis(ctx context.Context, firmID int64, from, until string) ([]BasisRow, error) {
	rows, err := db.Select[BasisRow](ctx, `WITH recognized AS (
		SELECT e.competence_month AS month, e.direction, e.amount_cents
		FROM finance_entries e JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
		WHERE e.firm_id = ? AND e.competence_month >= (? || '-01')::date AND e.competence_month < ((? || '-01')::date + interval '1 month')
		  AND c.nature NOT IN ('transferencia','passivo_terceiros','despesa_pessoal')
		  AND NOT EXISTS (SELECT 1 FROM finance_title_settlements s WHERE s.firm_id = e.firm_id AND (s.entry_id = e.id OR s.reversed_by_entry_id = e.id))
		UNION ALL
		SELECT t.competence_month, CASE t.kind WHEN 'receber' THEN 'entrada' ELSE 'saida' END, t.amount_cents
		FROM finance_titles t WHERE t.firm_id = ? AND t.status <> 'cancelado'
		  AND t.competence_month >= (? || '-01')::date AND t.competence_month < ((? || '-01')::date + interval '1 month')
	) SELECT to_char(month,'YYYY-MM') AS month, direction, sum(amount_cents)::text AS total_cents
	  FROM recognized GROUP BY 1, 2 ORDER BY 1, 2`, firmID, from, until, firmID, from, until)
	if rows == nil {
		rows = []BasisRow{}
	}

	return rows, err
}
