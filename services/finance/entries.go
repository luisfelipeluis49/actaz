package finance

import (
	"context"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

const personalExpenseMessage = "Despesas pessoais não podem ser lançadas nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição de lucros."

// CreateEntry creates an append-only ledger row after the manual-entry category check.
func CreateEntry(ctx context.Context, firmID int64, input NewEntry) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		if err := EnsureManualEntryCategory(ctx, firmID, input.CategoryID); err != nil {
			return 0, err
		}

		return CreateEntryTx(ctx, firmID, input)
	})
}

// EnsureManualEntryCategory refuses the categories reserved to linked flows.
func EnsureManualEntryCategory(ctx context.Context, firmID, categoryID int64) error {
	type row struct {
		Code   string `db:"code"`
		Nature string `db:"nature"`
	}
	rows, err := db.Select[row](ctx, "SELECT code, nature FROM finance_categories WHERE firm_id = ? AND id = ?", firmID, categoryID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
	}
	code := rows[0].Code
	switch {
	case rows[0].Nature == "passivo_terceiros", code == "valores_terceiros", code == "honorarios_sucumbencia",
		code == "passivo_fundos_clientes", strings.HasPrefix(code, "sucumbencia_"):
		return httperr.Field("category_id", "Esta categoria é reservada a fluxos financeiros vinculados e não pode ser lançada manualmente.")
	}

	return nil
}

// CreateEntryTx creates a ledger row inside the caller's transaction.
func CreateEntryTx(ctx context.Context, firmID int64, input NewEntry) (int64, error) {
	encrypted, err := crypt.EncryptString(ctx, input.Description)
	if err != nil {
		return 0, err
	}
	if err := checkEntryRefs(ctx, firmID, input); err != nil {
		return 0, err
	}
	id, err := insertEntry(ctx, firmID, input, encrypted)
	if err != nil {
		return 0, err
	}
	if input.ContactID != nil || input.LegalCaseID != nil {
		if _, err := db.Exec(ctx, "INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id) VALUES (?, ?, ?, ?)",
			firmID, id, input.ContactID, input.LegalCaseID); err != nil {
			return 0, err
		}
	}

	return id, AuditTx(ctx, firmID, input.AuditUserID, "finance.entry.created", "FinanceEntry", &id, map[string]any{"kind": input.Direction})
}

func checkEntryRefs(ctx context.Context, firmID int64, input NewEntry) error {
	form, err := db.Select[string](ctx, "SELECT legal_form FROM firms WHERE id = ? FOR SHARE", firmID)
	if err != nil || len(form) == 0 {
		return notFoundOrErr(err)
	}
	cat, err := loadCategoryShared(ctx, firmID, input.CategoryID)
	if err != nil {
		return err
	}
	active, err := db.Select[bool](ctx, "SELECT active FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, input.AccountID)
	if err != nil || len(active) == 0 {
		return notFoundOrErr(err)
	}
	if !cat.Active || !active[0] {
		return httperr.Field("account_id", "Selecione uma conta e categoria ativos.")
	}
	if form[0] != "autonomo_pf" && cat.Nature == "despesa_pessoal" {
		return httperr.Field("category_id", personalExpenseMessage)
	}

	return nil
}

func loadCategoryShared(ctx context.Context, firmID, categoryID int64) (Category, error) {
	rows, err := db.Select[Category](ctx, "SELECT id, code, name, nature, active FROM finance_categories WHERE firm_id = ? AND id = ? FOR SHARE", firmID, categoryID)
	if err != nil || len(rows) == 0 {
		return Category{}, notFoundOrErr(err)
	}

	return rows[0], nil
}

func insertEntry(ctx context.Context, firmID int64, input NewEntry, encrypted string) (int64, error) {
	return db.SelectOne[int64](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
		occurred_on, competence_month, description, created_by)
		VALUES (?, ?, ?, ?, ?, ?::date, ?::date, ?, ?) RETURNING id`,
		firmID, input.AccountID, input.CategoryID, input.AmountCents, input.Direction,
		input.OccurredOn, input.CompetenceMonth, encrypted, input.CreatedBy)
}

// Transfer creates both sides of a transfer in one transaction and returns its group id.
func Transfer(ctx context.Context, firmID int64, input NewTransfer) (string, error) {
	if input.AmountCents <= 0 || input.FromAccount == input.ToAccount {
		return "", httperr.Field("amount_brl", "Use contas diferentes e informe um valor positivo.")
	}
	encrypted, err := crypt.EncryptString(ctx, input.Description)
	if err != nil {
		return "", err
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (string, error) {
		categoryID, err := lockTransferRefs(ctx, firmID, input)
		if err != nil {
			return "", err
		}
		group, err := db.SelectOne[string](ctx, "SELECT gen_random_uuid()::text")
		if err != nil {
			return "", err
		}
		if err := insertTransferSides(ctx, firmID, input, categoryID, encrypted, group); err != nil {
			return "", err
		}
		err = auditTransfer(ctx, firmID, input.AuditUserID, group)

		return group, err
	})
}

func lockTransferRefs(ctx context.Context, firmID int64, input NewTransfer) (int64, error) {
	if _, err := db.Select[string](ctx, "SELECT legal_form FROM firms WHERE id = ? FOR SHARE", firmID); err != nil {
		return 0, err
	}
	cats, err := db.Select[int64](ctx, `SELECT id FROM finance_categories WHERE firm_id = ? AND code = 'transferencia_contas'
		AND nature = 'transferencia' AND active FOR SHARE`, firmID)
	if err != nil || len(cats) == 0 {
		return 0, notFoundOrErr(err)
	}
	lo, hi := min(input.FromAccount, input.ToAccount), max(input.FromAccount, input.ToAccount)
	for _, id := range []int64{lo, hi} {
		active, err := db.Select[bool](ctx, "SELECT active FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, id)
		if err != nil {
			return 0, err
		}
		if len(active) == 0 || !active[0] {
			return 0, httperr.Field("from_account_id", "Selecione duas contas ativas.")
		}
	}

	return cats[0], nil
}

func insertTransferSides(ctx context.Context, firmID int64, input NewTransfer, categoryID int64, encrypted, group string) error {
	sides := []struct {
		account   int64
		direction string
	}{{input.FromAccount, "saida"}, {input.ToAccount, "entrada"}}
	for _, side := range sides {
		if _, err := db.Exec(ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction,
			occurred_on, competence_month, description, created_by, transfer_group_id)
			VALUES (?, ?, ?, ?, ?, ?::date, ?::date, ?, ?, ?::uuid)`,
			firmID, side.account, categoryID, input.AmountCents, side.direction, input.OccurredOn,
			input.CompetenceMonth, encrypted, input.CreatedBy, group); err != nil {
			return err
		}
	}

	return nil
}

func auditTransfer(ctx context.Context, firmID, userID int64, group string) error {
	_, err := db.Exec(ctx, `INSERT INTO activity_log (firm_id, user_id, action, subject_type, subject_key, metadata, created_at)
		VALUES (?, ?, 'finance.transfer.created', 'FinanceTransfer', ?, '{"kind":"transferencia"}'::jsonb, now())`, firmID, userID, group)

	return err
}
