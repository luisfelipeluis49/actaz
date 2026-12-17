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

type originalSnapshot struct {
	AccountID  int64   `db:"account_id"`
	CategoryID int64   `db:"category_id"`
	Group      *string `db:"transfer_group_id"`
}

func lockOriginals(ctx context.Context, firmID, id int64) ([]original, error) {
	snap, err := db.Select[originalSnapshot](ctx, "SELECT account_id, category_id, transfer_group_id::text AS transfer_group_id FROM finance_entries WHERE firm_id = ? AND id = ?", firmID, id)
	if err != nil || len(snap) == 0 {
		return nil, notFoundOrErr(err)
	}
	if err := lockReversalRefs(ctx, firmID, snap[0].CategoryID, snap[0].AccountID, snap[0].Group); err != nil {
		return nil, err
	}

	return selectOriginals(ctx, firmID, id, snap[0].Group)
}

func selectOriginals(ctx context.Context, firmID, id int64, group *string) ([]original, error) {
	const cols = "SELECT id, account_id, category_id, amount_cents, direction FROM finance_entries WHERE firm_id = ? AND "
	var rows []original
	var err error
	if group != nil {
		rows, err = db.Select[original](ctx, cols+"transfer_group_id::text = ? ORDER BY id FOR UPDATE", firmID, *group)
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

func reversalAccounts(ctx context.Context, firmID, accountID int64, group *string) ([]int64, error) {
	if group == nil {
		return []int64{accountID}, nil
	}

	return db.Select[int64](ctx, "SELECT DISTINCT account_id FROM finance_entries WHERE firm_id = ? AND transfer_group_id::text = ? ORDER BY account_id", firmID, *group)
}

func lockReversalRefs(ctx context.Context, firmID, categoryID, accountID int64, group *string) error {
	if _, err := db.Select[string](ctx, "SELECT legal_form FROM firms WHERE id = ? FOR SHARE", firmID); err != nil {
		return err
	}
	if _, err := db.Select[int64](ctx, "SELECT id FROM finance_categories WHERE firm_id = ? AND id = ? FOR SHARE", firmID, categoryID); err != nil {
		return err
	}
	accounts, err := reversalAccounts(ctx, firmID, accountID, group)
	if err != nil {
		return err
	}
	for _, account := range accounts {
		if _, err := db.Select[int64](ctx, "SELECT id FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, account); err != nil {
			return err
		}
	}

	return nil
}

func insertReversals(ctx context.Context, firmID, clicked int64, originals []original, text ReverseText, createdBy int64, occurredOn string) (int64, error) {
	sealed, err := sealReversalText(ctx, text, occurredOn)
	if err != nil {
		return 0, err
	}
	group, err := reversalGroup(ctx, len(originals))
	if err != nil {
		return 0, err
	}

	return insertAllReversals(ctx, firmID, clicked, originals, sealed, createdBy, group)
}

func insertAllReversals(ctx context.Context, firmID, clicked int64, originals []original, sealed []string, createdBy int64, group *string) (int64, error) {
	var result int64
	for _, o := range originals {
		rid, err := insertReversal(ctx, firmID, o, sealed, createdBy, group)
		if err != nil {
			return 0, err
		}
		if o.ID == clicked {
			result = rid
		}
	}

	return result, nil
}

// sealReversalText returns description, reason (both encrypted) and occurred_on.
func sealReversalText(ctx context.Context, text ReverseText, occurredOn string) ([]string, error) {
	description, err := crypt.EncryptString(ctx, text.Description)
	if err != nil {
		return nil, err
	}
	reason, err := crypt.EncryptString(ctx, text.Reason)
	if err != nil {
		return nil, err
	}

	return []string{description, reason, occurredOn}, nil
}

func reversalGroup(ctx context.Context, count int) (*string, error) {
	return optionalGroup(ctx, count == 2)
}

// optionalGroup draws a new group uuid when wanted and returns nil otherwise.
func optionalGroup(ctx context.Context, wanted bool) (*string, error) {
	if !wanted {
		return nil, nil
	}
	g, err := db.SelectOne[string](ctx, "SELECT gen_random_uuid()::text")

	return &g, err
}

// insertReversal writes one opposing row; text holds description, reason and occurred_on.
func insertReversal(ctx context.Context, firmID int64, o original, text []string, createdBy int64, group *string) (int64, error) {
	direction := "entrada"
	if o.Direction == "entrada" {
		direction = "saida"
	}

	return db.SelectOne[int64](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
		occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted, transfer_group_id)
		VALUES (?, ?, ?, ?, ?, ?::date, date_trunc('month', ?::date)::date, ?, ?, ?, ?, ?::uuid) RETURNING id`,
		firmID, o.AccountID, o.CategoryID, o.AmountCents, direction, text[2], text[2], text[0], createdBy, o.ID, text[1], group)
}
