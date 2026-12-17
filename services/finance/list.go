package finance

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
)

// Entries lists the latest 500 ledger rows of the firm with decrypted text.
func Entries(ctx context.Context, firmID int64) ([]Entry, error) {
	rows, err := db.Select[Entry](ctx, entriesSQL, firmID)
	if err != nil {
		return nil, err
	}
	if rows == nil {
		rows = []Entry{}
	}
	for i := range rows {
		if err := decryptEntry(ctx, &rows[i]); err != nil {
			return nil, err
		}
	}

	return rows, nil
}

const entriesSQL = `SELECT e.id, e.account_id, a.name AS account_name, e.category_id, c.name AS category_name,
		c.nature, e.amount_cents::text AS amount_cents, e.direction, e.occurred_on::text AS occurred_on,
		e.competence_month::text AS competence_month, e.description,
		l.contact_id, l.legal_case_id, e.reverses_entry_id, e.reversal_reason_encrypted AS reversal_reason,
		ts.id AS active_title_settlement_id, e.transfer_group_id::text AS transfer_group_id
		FROM finance_entries e JOIN finance_accounts a ON a.firm_id = e.firm_id AND a.id = e.account_id
		JOIN finance_categories c ON c.firm_id = e.firm_id AND c.id = e.category_id
		LEFT JOIN finance_entry_links l ON l.firm_id = e.firm_id AND l.entry_id = e.id
		LEFT JOIN finance_title_settlements ts ON ts.firm_id = e.firm_id AND ts.entry_id = e.id AND ts.reversed_by_entry_id IS NULL
		WHERE e.firm_id = ? ORDER BY e.occurred_on DESC, e.id DESC LIMIT 500`

func decryptEntry(ctx context.Context, e *Entry) error {
	text, err := crypt.DecryptString(ctx, e.Description)
	if err != nil {
		return err
	}
	e.Description = text
	if e.ReversalReason == nil {
		return nil
	}
	reason, err := crypt.DecryptString(ctx, *e.ReversalReason)
	if err != nil {
		return err
	}
	e.ReversalReason = &reason

	return nil
}
