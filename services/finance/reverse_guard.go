package finance

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// clientFundEntries lists every ledger entry owned by the client-funds flow of one firm.
const clientFundEntries = `SELECT r.entry_id FROM client_fund_receipts r WHERE r.firm_id = ?
	UNION SELECT i.payout_entry_id FROM client_fund_statement_items i WHERE i.firm_id = ?
	UNION SELECT i.fee_entry_id FROM client_fund_statement_items i WHERE i.firm_id = ? AND i.fee_entry_id IS NOT NULL
	UNION SELECT i.fee_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id = ? AND i.fee_liability_entry_id IS NOT NULL
	UNION SELECT i.expense_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id = ? AND i.expense_liability_entry_id IS NOT NULL
	UNION SELECT i.tax_liability_entry_id FROM client_fund_statement_items i WHERE i.firm_id = ? AND i.tax_liability_entry_id IS NOT NULL
	UNION SELECT e.entry_id FROM client_fund_statement_expenses e WHERE e.firm_id = ?`

const clientFundEntrySources = 7

func guardReversible(ctx context.Context, firmID, id int64, originals []original) error {
	if err := guardClientFundEntry(ctx, firmID, id); err != nil {
		return err
	}
	for _, o := range originals {
		if err := guardOneOriginal(ctx, firmID, o.ID); err != nil {
			return err
		}
	}

	return nil
}

func guardClientFundEntry(ctx context.Context, firmID, id int64) error {
	query := "WITH fund(entry_id) AS (" + clientFundEntries + ") " +
		`SELECT EXISTS (SELECT 1 FROM finance_entries t WHERE t.firm_id = ? AND t.id = ?
			AND (t.id IN (SELECT entry_id FROM fund) OR t.reverses_entry_id IN (SELECT entry_id FROM fund)))
		AND current_setting('actaz.client_fund_reversal', true) IS DISTINCT FROM 'on'`
	args := make([]any, 0, clientFundEntrySources+2)
	for range clientFundEntrySources {
		args = append(args, firmID)
	}
	hit, err := db.SelectOne[bool](ctx, query, append(args, firmID, id)...)
	if err != nil {
		return err
	}
	if hit {
		return httperr.Field("reason", "Lançamentos de valores de terceiros só podem ser estornados pela reversão do recibo ou da prestação de contas.")
	}

	return nil
}

func guardOneOriginal(ctx context.Context, firmID, entryID int64) error {
	checks := []struct{ sql, message string }{
		{"SELECT EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = ? AND entry_id = ? AND reversed_by_entry_id IS NULL)", "Esta baixa deve ser estornada pela tela do título."},
		{"SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = ? AND reverses_entry_id = ?)", "Este lançamento já foi estornado."},
		{"SELECT EXISTS (SELECT 1 FROM bank_reconciliation_matches WHERE firm_id = ? AND entry_id = ? AND unmatched_at IS NULL)", "Desfaça a conciliação bancária antes de estornar este lançamento."},
	}
	for _, c := range checks {
		hit, err := db.SelectOne[bool](ctx, c.sql, firmID, entryID)
		if err != nil {
			return err
		}
		if hit {
			return httperr.Field("reason", c.message)
		}
	}

	return nil
}
