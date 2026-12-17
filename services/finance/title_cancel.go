package finance

import (
	"context"
	"strings"
	"unicode/utf8"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type titleState struct {
	Kind   string `db:"kind"`
	Status string `db:"status"`
}

// CancelTitle cancels a finance title that has no active settlements.
func CancelTitle(ctx context.Context, firmID, titleID int64, reason string, auditUserID int64) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		if err := LockFirm(ctx, firmID); err != nil {
			return err
		}

		return CancelTitleInTransaction(ctx, firmID, titleID, reason, auditUserID)
	})
}

// CancelTitleInTransaction cancels a title inside a caller-owned transaction.
func CancelTitleInTransaction(ctx context.Context, firmID, titleID int64, reason string, auditUserID int64) error {
	rows, err := db.Select[titleState](ctx, "SELECT kind, status FROM finance_titles WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, titleID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
	}
	if err := guardCancel(ctx, firmID, titleID, reason, rows[0]); err != nil {
		return err
	}
	if err := applyCancel(ctx, firmID, titleID, reason); err != nil {
		return err
	}

	return AuditTx(ctx, firmID, auditUserID, "finance.title.cancelled", "FinanceTitle", &titleID, map[string]any{"kind": rows[0].Kind})
}

func applyCancel(ctx context.Context, firmID, titleID int64, reason string) error {
	encrypted, err := crypt.EncryptString(ctx, strings.TrimSpace(reason))
	if err != nil {
		return err
	}
	if err := markTitleCancelled(ctx, firmID, titleID, encrypted); err != nil {
		return err
	}

	return runAfterCancel(ctx, firmID, titleID)
}

// guardCancel keeps linked titles on their owner flow and refuses a title with active settlements.
func guardCancel(ctx context.Context, firmID, titleID int64, reason string, state titleState) error {
	if err := guardLinkedCancel(ctx, firmID, titleID, "case_fee_event_titles", "actaz.case_fee_title_cancel", "Use o cancelamento do evento de honorários"); err != nil {
		return err
	}
	if strings.TrimSpace(reason) == "" || utf8.RuneCountInString(reason) > 160 {
		return httperr.Field("reason", "Informe o motivo do cancelamento (até 160 caracteres).")
	}
	if err := guardInvoiceCancel(ctx, firmID, titleID); err != nil {
		return err
	}
	active, err := exists(ctx, "SELECT 1 FROM finance_title_settlements WHERE firm_id = ? AND title_id = ? AND reversed_by_entry_id IS NULL", firmID, titleID)
	if err != nil {
		return err
	}
	if active || state.Status == "cancelado" {
		return httperr.Field("reason", "Só é possível cancelar títulos sem baixas ativas.")
	}

	return nil
}

func guardInvoiceCancel(ctx context.Context, firmID, titleID int64) error {
	linked, err := exists(ctx, "SELECT 1 FROM invoices WHERE firm_id = ? AND (receivable_title_id = ? OR expense_receivable_title_id = ?)", firmID, titleID, titleID)
	if err != nil {
		return err
	}
	inProgress, err := settingOn(ctx, "actaz.invoice_cancel")
	if err != nil {
		return err
	}
	if linked && !inProgress {
		return httperr.Field("reason", "Título vinculado à fatura; cancele pela fatura.")
	}

	return nil
}

func guardLinkedCancel(ctx context.Context, firmID, titleID int64, table, setting, message string) error {
	linked, err := exists(ctx, "SELECT 1 FROM "+table+" WHERE firm_id = ? AND finance_title_id = ?", firmID, titleID)
	if err != nil {
		return err
	}
	inProgress, err := settingOn(ctx, setting)
	if err != nil {
		return err
	}
	if linked && !inProgress {
		return httperr.Field("reason", message)
	}

	return nil
}

func markTitleCancelled(ctx context.Context, firmID, titleID int64, encrypted string) error {
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_title_status', 'on', true)"); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "UPDATE finance_titles SET status = 'cancelado', cancellation_reason_encrypted = ? WHERE firm_id = ? AND id = ?", encrypted, firmID, titleID); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "UPDATE collection_outbox SET status = 'cancelado' WHERE firm_id = ? AND title_id = ? AND status = 'pendente'", firmID, titleID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "UPDATE collection_reminders SET active = false WHERE firm_id = ? AND title_id = ? AND active = true", firmID, titleID)

	return err
}
