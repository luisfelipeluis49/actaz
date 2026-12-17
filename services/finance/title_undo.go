package finance

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type undoSnapshot struct {
	TitleID    int64  `db:"title_id"`
	EntryID    int64  `db:"entry_id"`
	CategoryID int64  `db:"category_id"`
	Kind       string `db:"kind"`
	AccountID  int64  `db:"account_id"`
	Amount     int64  `db:"amount_cents"`
	Direction  string `db:"direction"`
}

// UndoTitleSettlement reverses one settlement with an opposing ledger entry and returns that entry id.
func UndoTitleSettlement(ctx context.Context, firmID, settlementID, createdBy, auditUserID int64, reversedOn string) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return UndoTitleSettlementTx(ctx, firmID, settlementID, createdBy, auditUserID, reversedOn)
	})
}

// UndoTitleSettlementTx reverses a settlement inside the caller's transaction.
func UndoTitleSettlementTx(ctx context.Context, firmID, settlementID, createdBy, auditUserID int64, reversedOn string) (int64, error) {
	if err := LockFirm(ctx, firmID); err != nil {
		return 0, err
	}
	snap, err := lockUndoRows(ctx, firmID, settlementID)
	if err != nil {
		return 0, err
	}
	reversalID, err := insertSettlementReversal(ctx, firmID, snap, createdBy, reversedOn)
	if err != nil {
		return 0, err
	}
	event := ReversalEvent{FirmID: firmID, TitleID: snap.TitleID, ReversedOn: reversedOn, MembershipID: createdBy, ActorID: auditUserID}
	if err := finishUndo(ctx, settlementID, reversalID, snap, event); err != nil {
		return 0, err
	}
	meta := map[string]any{"kind": snap.Kind, "settlement_id": settlementID, "reversal_entry_id": reversalID}

	return reversalID, AuditTx(ctx, firmID, auditUserID, "finance.title.settlement_reversed", "FinanceTitle", &snap.TitleID, meta)
}

func finishUndo(ctx context.Context, settlementID, reversalID int64, snap undoSnapshot, event ReversalEvent) error {
	if _, err := db.Exec(ctx, "UPDATE finance_title_settlements SET reversed_by_entry_id = ? WHERE firm_id = ? AND id = ?", reversalID, event.FirmID, settlementID); err != nil {
		return err
	}
	if err := reopenCollection(ctx, event.FirmID, snap.TitleID); err != nil {
		return err
	}

	return runAfterReversal(ctx, event)
}

func lockShared(ctx context.Context, firmID int64, snap undoSnapshot) error {
	if _, err := db.Select[int64](ctx, "SELECT id FROM finance_categories WHERE firm_id = ? AND id = ? FOR SHARE", firmID, snap.CategoryID); err != nil {
		return err
	}
	_, err := db.Select[int64](ctx, "SELECT id FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, snap.AccountID)

	return err
}

func lockUndoRows(ctx context.Context, firmID, settlementID int64) (undoSnapshot, error) {
	rows, err := db.Select[undoSnapshot](ctx, `SELECT s.title_id, s.entry_id, t.category_id, t.kind, e.account_id, e.amount_cents, e.direction
		FROM finance_title_settlements s JOIN finance_titles t ON t.firm_id = s.firm_id AND t.id = s.title_id
		JOIN finance_entries e ON e.firm_id = s.firm_id AND e.id = s.entry_id
		WHERE s.firm_id = ? AND s.id = ?`, firmID, settlementID)
	if err != nil || len(rows) == 0 {
		return undoSnapshot{}, notFoundOrErr(err)
	}
	snap := rows[0]
	if err := guardUndo(ctx, firmID, settlementID); err != nil {
		return snap, err
	}
	if err := lockShared(ctx, firmID, snap); err != nil {
		return snap, err
	}

	return snap, lockUndoTargets(ctx, firmID, settlementID, snap)
}

func lockUndoTargets(ctx context.Context, firmID, settlementID int64, snap undoSnapshot) error {
	for _, target := range []struct {
		table string
		id    int64
	}{{"finance_entries", snap.EntryID}, {"finance_titles", snap.TitleID}, {"finance_title_settlements", settlementID}} {
		if err := requireRow(ctx, lockSQL[target.table], firmID, target.id); err != nil {
			return err
		}
	}
	reversed, err := exists(ctx, "SELECT 1 FROM finance_entries WHERE firm_id = ? AND reverses_entry_id = ?", firmID, snap.EntryID)
	if err != nil {
		return err
	}
	if reversed {
		return httperr.Field("settlement_id", "Esta baixa já foi estornada.")
	}

	return nil
}

var lockSQL = map[string]string{
	"finance_entries":           "SELECT id FROM finance_entries WHERE firm_id = ? AND id = ? FOR UPDATE",
	"finance_titles":            "SELECT id FROM finance_titles WHERE firm_id = ? AND id = ? FOR UPDATE",
	"finance_title_settlements": "SELECT id FROM finance_title_settlements WHERE firm_id = ? AND id = ? FOR UPDATE",
}

// guardUndo refuses settlements owned by the provider reconciliation or by a client-fund statement.
func guardUndo(ctx context.Context, firmID, settlementID int64) error {
	provider, err := exists(ctx, `SELECT 1 FROM finance_charge_settlements cs JOIN finance_title_settlements s ON s.firm_id = cs.firm_id AND s.entry_id = cs.entry_id
		WHERE s.firm_id = ? AND s.id = ? AND cs.kind = 'receipt'`, firmID, settlementID)
	if err != nil {
		return err
	}
	if provider {
		return httperr.Field("settlement_id", "Baixas recebidas por provedor devem ser tratadas pela conciliação da cobrança.")
	}
	statement, err := exists(ctx, statementSettlementSQL, firmID, settlementID, firmID, settlementID)
	if err != nil {
		return err
	}
	if statement {
		return httperr.Field("settlement_id", "Estorne primeiro a prestação de contas que produziu esta baixa.")
	}

	return nil
}

const statementSettlementSQL = `SELECT 1 FROM client_fund_statement_fee_settlements f
	JOIN client_fund_statements s ON s.firm_id = f.firm_id AND s.id = f.statement_id
	WHERE f.firm_id = ? AND f.settlement_id = ?
	  AND NOT EXISTS (SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id = s.firm_id AND r.statement_id = s.id)
	UNION ALL
	SELECT 1 FROM client_fund_statement_expenses e
	JOIN client_fund_statements s ON s.firm_id = e.firm_id AND s.id = e.statement_id
	JOIN finance_title_settlements ts ON ts.firm_id = e.firm_id AND ts.entry_id = e.entry_id
	WHERE e.firm_id = ? AND ts.id = ?
	  AND NOT EXISTS (SELECT 1 FROM client_fund_statement_reversals r WHERE r.firm_id = s.firm_id AND r.statement_id = s.id)`

func insertSettlementReversal(ctx context.Context, firmID int64, snap undoSnapshot, createdBy int64, reversedOn string) (int64, error) {
	encrypted, err := crypt.EncryptString(ctx, "Estorno de baixa")
	if err != nil {
		return 0, err
	}
	direction := "entrada"
	if snap.Direction == "entrada" {
		direction = "saida"
	}
	id, err := insertUndoEntry(ctx, firmID, snap, direction, []string{reversedOn, encrypted}, createdBy)
	if err != nil {
		return 0, err
	}
	_, err = db.Exec(ctx, `INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id)
		SELECT firm_id, ?, contact_id, legal_case_id FROM finance_entry_links WHERE firm_id = ? AND entry_id = ?`, id, firmID, snap.EntryID)

	return id, err
}

// insertUndoEntry opens the undo window for the append-only trigger, writes the reversal and closes it again.
func insertUndoEntry(ctx context.Context, firmID int64, snap undoSnapshot, direction string, text []string, createdBy int64) (int64, error) {
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.finance_title_settlement_undo', 'on', true)"); err != nil {
		return 0, err
	}
	id, err := db.SelectOne[int64](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on,
		competence_month, description, created_by, reverses_entry_id, reversal_reason_encrypted)
		VALUES (?, ?, ?, ?, ?, ?::date, date_trunc('month', ?::date)::date, ?, ?, ?, ?) RETURNING id`,
		firmID, snap.AccountID, snap.CategoryID, snap.Amount, direction, text[0], text[0], text[1], createdBy, snap.EntryID, text[1])
	if err != nil {
		return 0, err
	}
	_, err = db.Exec(ctx, "SELECT set_config('actaz.finance_title_settlement_undo', 'off', true)")

	return id, err
}

// reopenCollection reactivates the future reminders that a full settlement had switched off.
func reopenCollection(ctx context.Context, firmID, titleID int64) error {
	_, err := db.Exec(ctx, `UPDATE collection_reminders r SET active = true, status = CASE WHEN EXISTS (
			SELECT 1 FROM finance_title_links l JOIN contacts c ON c.firm_id = l.firm_id AND c.id = l.contact_id
			WHERE l.firm_id = r.firm_id AND l.title_id = r.title_id AND c.contact_type = 'client'
			  AND ((r.channel = 'email' AND c.email IS NOT NULL) OR (r.channel = 'whatsapp' AND c.phone IS NOT NULL))
		) THEN 'agendada' ELSE 'sem_destinatario' END
		FROM finance_titles t WHERE r.firm_id = ? AND r.title_id = ? AND r.active = false
		  AND r.scheduled_at > now() AND t.firm_id = r.firm_id AND t.id = r.title_id AND t.status IN ('aberto', 'parcial')
		  AND NOT EXISTS (SELECT 1 FROM collection_outbox o WHERE o.firm_id = r.firm_id AND o.reminder_id = r.id AND o.status = 'enviado')`, firmID, titleID)

	return err
}
