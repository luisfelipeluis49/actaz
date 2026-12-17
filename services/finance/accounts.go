package finance

import (
	"context"
	"encoding/json"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Accounts lists all finance accounts for a firm with their current balances.
func Accounts(ctx context.Context, firmID int64) ([]Account, error) {
	rows, err := db.Select[Account](ctx, `SELECT a.id, a.kind, a.name, a.bank_code, a.branch, a.account_number_last4,
		a.account_number_encrypted IS NOT NULL AS account_number_present,
		a.active, a.opening_balance_cents::text AS opening_balance_cents,
		a.opened_on::text AS opened_on, b.balance_cents::text AS balance_cents
		FROM finance_accounts a JOIN finance_account_balances b ON b.firm_id = a.firm_id AND b.account_id = a.id
		WHERE a.firm_id = ? ORDER BY a.active DESC, a.name, a.id`, firmID)
	if rows == nil {
		rows = []Account{}
	}

	return rows, err
}

// CreateAccount creates a new finance account and records an audit event.
func CreateAccount(ctx context.Context, firmID int64, input NewAccount) (int64, error) {
	encVal, last4, err := encryptAccountNumber(ctx, input.AccountNumber)
	if err != nil {
		return 0, err
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		if err := LockFirm(ctx, firmID); err != nil {
			return 0, err
		}
		id, err := insertAccount(ctx, firmID, input, encVal, last4)
		if err != nil {
			return 0, err
		}
		err = AuditTx(ctx, firmID, input.AuditUserID, "finance.account.created", "FinanceAccount", &id, map[string]any{"kind": input.Kind})

		return id, err
	})
}

func encryptAccountNumber(ctx context.Context, num *string) (*string, *string, error) {
	if num == nil {
		return nil, nil, nil
	}
	enc, err := crypt.From(ctx)
	if err != nil {
		return nil, nil, err
	}
	cipher, err := crypt.NewEncrypted(*num).Encrypt(enc)
	if err != nil {
		return nil, nil, err
	}
	var last4 *string
	if len(*num) >= 6 {
		tail := (*num)[len(*num)-4:]
		last4 = &tail
	}

	return &cipher, last4, nil
}

func insertAccount(ctx context.Context, firmID int64, input NewAccount, encVal, last4 *string) (int64, error) {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO finance_accounts (firm_id, kind, name, bank_code, branch,
		account_number_encrypted, account_number_last4, opening_balance_cents, opened_on)
		VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?::date) RETURNING id`,
		firmID, input.Kind, input.Name, input.BankCode, input.Branch, encVal, last4, input.OpeningBalanceCents, input.OpenedOn)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0].ID, nil
}

// LockFirm acquires a row-level lock on the firm row.
func LockFirm(ctx context.Context, firmID int64) error {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, "SELECT id FROM firms WHERE id = ? FOR UPDATE", firmID)
	if err != nil {
		return err
	}
	if len(rows) == 0 {
		return httperr.NotFound()
	}

	return nil
}

// AuditTx writes an append-only activity_log entry inside the current transaction.
func AuditTx(ctx context.Context, firmID, userID int64, action, subjectType string, subjectID *int64, metadata any) error {
	raw, err := json.Marshal(metadata)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, `INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_id, metadata, created_at)
		VALUES (?, ?, ?, ?, ?, ?::jsonb, now())`, firmID, userID, action, subjectType, subjectID, string(raw))

	return err
}
