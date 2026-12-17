package finance

import (
	"context"
	"strings"
	"unicode/utf8"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type original struct {
	ID          int64  `db:"id"`
	AccountID   int64  `db:"account_id"`
	CategoryID  int64  `db:"category_id"`
	AmountCents int64  `db:"amount_cents"`
	Direction   string `db:"direction"`
}

// ReverseEntry appends the mirrored rows of an entry (or of its whole transfer group).
func ReverseEntry(ctx context.Context, firmID, id int64, reason string, createdBy, auditUserID int64, occurredOn string) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return ReverseEntryTx(ctx, firmID, id, ReverseText{Reason: reason, Description: "Estorno de lançamento"}, createdBy, auditUserID, occurredOn)
	})
}

// ReverseEntryTx reverses inside the caller's transaction with explicit text.
func ReverseEntryTx(ctx context.Context, firmID, id int64, text ReverseText, createdBy, auditUserID int64, occurredOn string) (int64, error) {
	if strings.TrimSpace(text.Reason) == "" || utf8.RuneCountInString(text.Reason) > 160 {
		return 0, httperr.Field("reason", "Informe um motivo para o estorno (até 160 caracteres).")
	}
	originals, err := lockOriginals(ctx, firmID, id)
	if err != nil {
		return 0, err
	}
	if err := guardReversible(ctx, firmID, id, originals); err != nil {
		return 0, err
	}
	reversalID, err := insertReversals(ctx, firmID, id, originals, text, createdBy, occurredOn)
	if err != nil {
		return 0, err
	}
	err = AuditTx(ctx, firmID, auditUserID, "finance.entry.reversed", "FinanceEntry", &reversalID, map[string]any{"reverses_entry_id": id})

	return reversalID, err
}

func lockOriginals(ctx context.Context, firmID, id int64) ([]original, error) {
	snap, err := db.Select[struct {
		AccountID  int64   `db:"account_id"`
		CategoryID int64   `db:"category_id"`
		Group      *string `db:"transfer_group_id"`
	}](ctx, "SELECT account_id, category_id, transfer_group_id::text AS transfer_group_id FROM finance_entries WHERE firm_id = ? AND id = ?", firmID, id)
	if err != nil || len(snap) == 0 {
		return nil, notFoundOrErr(err)
	}
	if err := lockReversalRefs(ctx, firmID, snap[0].CategoryID, snap[0].AccountID, snap[0].Group); err != nil {
		return nil, err
	}
	const cols = "SELECT id, account_id, category_id, amount_cents, direction FROM finance_entries WHERE firm_id = ? AND "
	var rows []original
	if snap[0].Group != nil {
		rows, err = db.Select[original](ctx, cols+"transfer_group_id::text = ? ORDER BY id FOR UPDATE", firmID, *snap[0].Group)
	} else {
		rows, err = db.Select[original](ctx, cols+"id = ? FOR UPDATE", firmID, id)
	}
	if err != nil {
		return nil, err
	}
	for _, row := range rows {
		if row.ID == id {
			return rows, nil
		}
	}

	return nil, httperr.NotFound()
}

func lockReversalRefs(ctx context.Context, firmID, categoryID, accountID int64, group *string) error {
	if _, err := db.Select[string](ctx, "SELECT legal_form FROM firms WHERE id = ? FOR SHARE", firmID); err != nil {
		return err
	}
	if _, err := db.Select[int64](ctx, "SELECT id FROM finance_categories WHERE firm_id = ? AND id = ? FOR SHARE", firmID, categoryID); err != nil {
		return err
	}
	accounts := []int64{accountID}
	if group != nil {
		var err error
		accounts, err = db.Select[int64](ctx, "SELECT DISTINCT account_id FROM finance_entries WHERE firm_id = ? AND transfer_group_id::text = ? ORDER BY account_id", firmID, *group)
		if err != nil {
			return err
		}
	}
	for _, account := range accounts {
		if _, err := db.Select[int64](ctx, "SELECT id FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, account); err != nil {
			return err
		}
	}

	return nil
}

func insertReversals(ctx context.Context, firmID, clicked int64, originals []original, text ReverseText, createdBy int64, occurredOn string) (int64, error) {
	description, err := crypt.EncryptString(ctx, text.Description)
	if err != nil {
		return 0, err
	}
	reason, err := crypt.EncryptString(ctx, text.Reason)
	if err != nil {
		return 0, err
	}
	var group *string
	if len(originals) == 2 {
		g, err := db.SelectOne[string](ctx, "SELECT gen_random_uuid()::text")
		if err != nil {
			return 0, err
		}
		group = &g
	}
	var result int64
	for _, o := range originals {
		direction := "entrada"
		if o.Direction == "entrada" {
			direction = "saida"
		}
		rid, err := db.SelectOne[int64](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
			occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted, transfer_group_id)
			VALUES (?, ?, ?, ?, ?, ?::date, date_trunc('month', ?::date)::date, ?, ?, ?, ?, ?::uuid) RETURNING id`,
			firmID, o.AccountID, o.CategoryID, o.AmountCents, direction, occurredOn, occurredOn, description, createdBy, o.ID, reason, group)
		if err != nil {
			return 0, err
		}
		if o.ID == clicked {
			result = rid
		}
	}

	return result, nil
}
