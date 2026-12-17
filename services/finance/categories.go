package finance

import (
	"context"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// Categories lists the firm's categories, active first.
func Categories(ctx context.Context, firmID int64) ([]Category, error) {
	rows, err := db.Select[Category](ctx, `SELECT id, code, name, nature, active FROM finance_categories
		WHERE firm_id = ? ORDER BY active DESC, nature, name, id`, firmID)
	if rows == nil {
		rows = []Category{}
	}

	return rows, err
}

// CreateCategory adds a category to the firm.
func CreateCategory(ctx context.Context, firmID int64, code, name, nature string, auditUserID int64) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		if err := LockFirm(ctx, firmID); err != nil {
			return 0, err
		}
		id, err := db.SelectOne[int64](ctx, "INSERT INTO finance_categories (firm_id, code, name, nature) VALUES (?, ?, ?, ?) RETURNING id",
			firmID, code, name, nature)
		if err != nil {
			return 0, err
		}

		return id, AuditTx(ctx, firmID, auditUserID, "finance.category.created", "FinanceCategory", &id, map[string]any{"nature": nature})
	})
}

// UpdateCategory renames, toggles or (before any entry) changes the nature of a category.
func UpdateCategory(ctx context.Context, firmID, id int64, name string, active bool, nature string, auditUserID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if err := LockFirm(ctx, firmID); err != nil {
			return err
		}
		current, err := db.Select[string](ctx, "SELECT nature FROM finance_categories WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, id)
		if err != nil || len(current) == 0 {
			return notFoundOrErr(err)
		}
		if err := guardNatureChange(ctx, firmID, id, current[0], nature); err != nil {
			return err
		}
		if _, err := db.Exec(ctx, "UPDATE finance_categories SET name = ?, active = ?, nature = ? WHERE firm_id = ? AND id = ?",
			name, active, nature, firmID, id); err != nil {
			return err
		}

		return AuditTx(ctx, firmID, auditUserID, "finance.category.updated", "FinanceCategory", &id, map[string]any{})
	})
}

func guardNatureChange(ctx context.Context, firmID, id int64, current, next string) error {
	if current == next {
		return nil
	}
	used, err := db.SelectOne[bool](ctx, "SELECT EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = ? AND category_id = ?)", firmID, id)
	if err != nil {
		return err
	}
	if used {
		return httperr.Field("nature", "A natureza não pode ser alterada após o primeiro lançamento nesta categoria.")
	}

	return nil
}

// SetAccountActive deactivates or reactivates an account.
func SetAccountActive(ctx context.Context, firmID, id int64, active bool, auditUserID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if err := LockFirm(ctx, firmID); err != nil {
			return err
		}
		ids, err := db.Select[int64](ctx, "SELECT id FROM finance_accounts WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, id)
		if err != nil || len(ids) == 0 {
			return notFoundOrErr(err)
		}
		if _, err := db.Exec(ctx, "UPDATE finance_accounts SET active = ?, updated_at = now() WHERE firm_id = ? AND id = ?", active, firmID, id); err != nil {
			return err
		}
		action := "finance.account.deactivated"
		if active {
			action = "finance.account.reactivated"
		}

		return AuditTx(ctx, firmID, auditUserID, action, "FinanceAccount", &id, map[string]any{})
	})
}

// UpdateFiscalProfile saves the firm's legal form, tax regime and revenue recognition.
func UpdateFiscalProfile(ctx context.Context, firmID int64, legalForm, taxRegime, recognition string, override bool, auditUserID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if err := LockFirm(ctx, firmID); err != nil {
			return err
		}
		if override {
			if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_recognition_override', 'on', true)"); err != nil {
				return err
			}
		}
		if _, err := db.Exec(ctx, "UPDATE firms SET legal_form = ?, tax_regime = ?, revenue_recognition = ?, updated_at = now() WHERE id = ?",
			legalForm, taxRegime, recognition, firmID); err != nil {
			return err
		}

		return AuditTx(ctx, firmID, auditUserID, "finance.fiscal_profile.updated", "Firm", &firmID, map[string]any{"kind": taxRegime})
	})
}
