package finance

import (
	"context"
	"strings"
	"unicode/utf8"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type undoSnapshotRow struct {
	TitleID    int64  `db:"title_id"`
	EntryID    int64  `db:"entry_id"`
	CategoryID int64  `db:"category_id"`
	Kind       string `db:"kind"`
	AccountID  int64  `db:"account_id"`
	Amount     int64  `db:"amount_cents"`
	Direction  string `db:"direction"`
}

// CancelTitle cancels a finance title if it has no active settlements or external lifecycle guards.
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
	kind, err := validateCancelTitle(ctx, firmID, titleID, reason)
	if err != nil {
		return err
	}
	encReason, err := encryptString(ctx, strings.TrimSpace(reason))
	if err != nil {
		return err
	}
	if err := markTitleCancelled(ctx, firmID, titleID, encReason); err != nil {
		return err
	}
	if hooks.OnCancel != nil {
		if err := hooks.OnCancel(ctx, firmID, titleID); err != nil {
			return err
		}
	}

	return AuditTx(ctx, firmID, auditUserID, "finance.title.cancelled", "FinanceTitle", &titleID, map[string]any{"kind": kind})
}

func validateCancelTitle(ctx context.Context, firmID, titleID int64, reason string) (string, error) {
	type row struct {
		Kind   string `db:"kind"`
		Status string `db:"status"`
	}
	rows, err := db.Select[row](ctx, "SELECT kind, status FROM finance_titles WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, titleID)
	if err != nil || len(rows) == 0 {
		return "", notFoundOrErr(err)
	}
	if err := guardFeeAndInvoiceCancel(ctx, firmID, titleID, reason); err != nil {
		return "", err
	}
	if rows[0].Status == "cancelado" || hasRow(ctx, "SELECT 1 FROM finance_title_settlements WHERE firm_id = ? AND title_id = ? AND reversed_by_entry_id IS NULL LIMIT 1", firmID, titleID) {
		return "", httperr.Field("reason", "Só é possível cancelar títulos sem baixas ativas.")
	}

	return rows[0].Kind, nil
}

func guardFeeAndInvoiceCancel(ctx context.Context, firmID, titleID int64, reason string) error {
	feeLinked := hasRow(ctx, "SELECT 1 FROM case_fee_event_titles WHERE firm_id = ? AND finance_title_id = ? LIMIT 1", firmID, titleID)
	feeFlag := settingIsOn(ctx, "actaz.case_fee_title_cancel")
	if feeLinked && !feeFlag {
		return httperr.Field("reason", "Use o cancelamento do evento de honorários")
	}
	if strings.TrimSpace(reason) == "" || utf8.RuneCountInString(reason) > 160 {
		return httperr.Field("reason", "Informe o motivo do cancelamento (até 160 caracteres).")
	}
	invLinked := hasRow(ctx, "SELECT 1 FROM invoices WHERE firm_id = ? AND (receivable_title_id = ? OR expense_receivable_title_id = ?) LIMIT 1", firmID, titleID, titleID)
	if invLinked && !settingIsOn(ctx, "actaz.invoice_cancel") {
		return httperr.Field("reason", "Título vinculado à fatura; cancele pela fatura.")
	}

	return nil
}

func markTitleCancelled(ctx context.Context, firmID, titleID int64, encReason string) error {
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_title_status', 'on', true)"); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "UPDATE finance_titles SET status = 'cancelado', cancellation_reason_encrypted = ? WHERE firm_id = ? AND id = ?", encReason, firmID, titleID); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "UPDATE collection_outbox SET status = 'cancelado' WHERE firm_id = ? AND title_id = ? AND status = 'pendente'", firmID, titleID); err != nil {
		return err
	}
	_, err := db.Exec(ctx, "UPDATE collection_reminders SET active = false WHERE firm_id = ? AND title_id = ? AND active = true", firmID, titleID)

	return err
}

// UndoTitleSettlement reverses a title settlement.
func UndoTitleSettlement(ctx context.Context, firmID, settlementID, createdBy, auditUserID int64, reversedOn string) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return UndoTitleSettlementTx(ctx, firmID, settlementID, createdBy, auditUserID, reversedOn)
	})
}

// UndoTitleSettlementTx reverses a title settlement inside an active transaction.
func UndoTitleSettlementTx(ctx context.Context, firmID, settlementID, createdBy, auditUserID int64, reversedOn string) (int64, error) {
	if err := LockFirm(ctx, firmID); err != nil {
		return 0, err
	}
	snap, err := loadUndoSnapshot(ctx, firmID, settlementID)
	if err != nil {
		return 0, err
	}
	if err := guardUndoSettlement(ctx, firmID, settlementID, snap); err != nil {
		return 0, err
	}

	return executeUndoSettlement(ctx, firmID, settlementID, createdBy, auditUserID, reversedOn, snap)
}

func loadUndoSnapshot(ctx context.Context, firmID, settlementID int64) (undoSnapshotRow, error) {
	rows, err := db.Select[undoSnapshotRow](ctx, `SELECT s.title_id, s.entry_id, t.category_id, t.kind, e.account_id, e.amount_cents, e.direction
		FROM finance_title_settlements s JOIN finance_titles t ON t.firm_id = s.firm_id AND t.id = s.title_id
		JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
		WHERE s.firm_id = ? AND s.id = ?`, firmID, settlementID)
	if err != nil || len(rows) == 0 {
		return undoSnapshotRow{}, notFoundOrErr(err)
	}

	return rows[0], nil
}

func guardUndoSettlement(ctx context.Context, firmID, settlementID int64, snap undoSnapshotRow) error {
	if hasRow(ctx, `SELECT 1 FROM finance_charge_settlements cs JOIN finance_title_settlements s ON s.firm_id = cs.firm_id AND s.entry_id = cs.entry_id
		WHERE s.firm_id = ? AND s.id = ? AND cs.kind = 'receipt' LIMIT 1`, firmID, settlementID) {
		return httperr.Field("settlement_id", "Baixas recebidas por provedor devem ser tratadas pela conciliação da cobrança.")
	}
	if hasRow(ctx, "SELECT 1 FROM finance_entries WHERE firm_id = ? AND reverses_entry_id = ? LIMIT 1", firmID, snap.EntryID) {
		return httperr.Field("settlement_id", "Esta baixa já foi estornada.")
	}

	return lockUndoRows(ctx, firmID, settlementID, snap)
}

func lockUndoRows(ctx context.Context, firmID, settlementID int64, snap undoSnapshotRow) error {
	for _, q := range []struct {
		sql string
		id  int64
	}{
		{"SELECT id FROM finance_entries WHERE firm_id = ? AND id = ? FOR UPDATE", snap.EntryID},
		{"SELECT id FROM finance_titles WHERE firm_id = ? AND id = ? FOR UPDATE", snap.TitleID},
		{"SELECT id FROM finance_title_settlements WHERE firm_id = ? AND id = ? FOR UPDATE", settlementID},
	} {
		if !hasRow(ctx, q.sql, firmID, q.id) {
			return httperr.NotFound()
		}
	}

	return nil
}

func executeUndoSettlement(ctx context.Context, firmID, settlementID, createdBy, auditUserID int64, reversedOn string, snap undoSnapshotRow) (int64, error) {
	revID, err := insertReversalEntry(ctx, firmID, createdBy, reversedOn, snap)
	if err != nil {
		return 0, err
	}
	if _, err := db.Exec(ctx, "UPDATE finance_title_settlements SET reversed_by_entry_id = ? WHERE firm_id = ? AND id = ?", revID, firmID, settlementID); err != nil {
		return 0, err
	}
	if hooks.OnReversal != nil {
		if err := hooks.OnReversal(ctx, firmID, snap.TitleID, reversedOn, createdBy, auditUserID); err != nil {
			return 0, err
		}
	}
	meta := map[string]any{"kind": snap.Kind, "settlement_id": settlementID, "reversal_entry_id": revID}
	err = AuditTx(ctx, firmID, auditUserID, "finance.title.settlement_reversed", "FinanceTitle", &snap.TitleID, meta)

	return revID, err
}

func insertReversalEntry(ctx context.Context, firmID, createdBy int64, reversedOn string, snap undoSnapshotRow) (int64, error) {
	encrypted, err := encryptString(ctx, "Estorno de baixa")
	if err != nil {
		return 0, err
	}
	revDir := "entrada"
	if snap.Direction == "entrada" {
		revDir = "saida"
	}
	if _, err := db.Exec(ctx, "SET LOCAL actaz.finance_title_settlement_undo = 'on'"); err != nil {
		return 0, err
	}
	revID, err := insertReversalRow(ctx, firmID, createdBy, reversedOn, revDir, encrypted, snap)
	if err != nil {
		return 0, err
	}
	_, _ = db.Exec(ctx, "SET LOCAL actaz.finance_title_settlement_undo = 'off'")
	_ = copyEntryLinks(ctx, firmID, snap.EntryID, revID)

	return revID, nil
}

func insertReversalRow(ctx context.Context, firmID, createdBy int64, reversedOn, revDir, encrypted string, snap undoSnapshotRow) (int64, error) {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted)
		VALUES (?, ?, ?, ?, ?, ?::date, date_trunc('month', ?::date)::date, ?, ?, ?, ?) RETURNING id`,
		firmID, snap.AccountID, snap.CategoryID, snap.Amount, revDir, reversedOn, reversedOn, encrypted, createdBy, snap.EntryID, encrypted)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0].ID, nil
}

func copyEntryLinks(ctx context.Context, firmID, srcEntryID, dstEntryID int64) error {
	type linkRow struct {
		ContactID   *int64 `db:"contact_id"`
		LegalCaseID *int64 `db:"legal_case_id"`
	}
	rows, err := db.Select[linkRow](ctx, "SELECT contact_id, legal_case_id FROM finance_entry_links WHERE firm_id = ? AND entry_id = ?", firmID, srcEntryID)
	if err != nil || len(rows) == 0 {
		return err
	}
	_, err = db.Exec(ctx, "INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id) VALUES (?, ?, ?, ?)",
		firmID, dstEntryID, rows[0].ContactID, rows[0].LegalCaseID)

	return err
}

func hasRow(ctx context.Context, sql string, args ...any) bool {
	type one struct {
		Val int `db:"val"`
	}
	rows, err := db.Select[one](ctx, sql, args...)

	return err == nil && len(rows) > 0
}

func settingIsOn(ctx context.Context, key string) bool {
	type flagRow struct {
		On bool `db:"on"`
	}
	rows, err := db.Select[flagRow](ctx, "SELECT COALESCE(current_setting(?, true), '') = 'on' AS on", key)

	return err == nil && len(rows) > 0 && rows[0].On
}
