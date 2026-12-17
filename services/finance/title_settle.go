package finance

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type settleTitleRow struct {
	AmountCents     int64  `db:"amount_cents"`
	Status          string `db:"status"`
	Kind            string `db:"kind"`
	CategoryID      int64  `db:"category_id"`
	CompetenceMonth string `db:"competence_month"`
	Nature          string `db:"nature"`
	CategoryCode    string `db:"category_code"`
	CategoryActive  bool   `db:"category_active"`
}

// SettleTitle records a settlement on a finance title and returns its ledger entry id.
func SettleTitle(ctx context.Context, firmID, titleID int64, input NewSettlement) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return SettleTitleTx(ctx, firmID, titleID, input)
	})
}

// SettleTitleTx settles a title inside an active transaction.
func SettleTitleTx(ctx context.Context, firmID, titleID int64, input NewSettlement) (int64, error) {
	amount, err := settlementAmount(input)
	if err != nil {
		return 0, err
	}
	title, err := prepareSettlement(ctx, firmID, titleID, input)
	if err != nil {
		return 0, err
	}

	return bookSettlement(ctx, firmID, titleID, input, amount, title)
}

func prepareSettlement(ctx context.Context, firmID, titleID int64, input NewSettlement) (settleTitleRow, error) {
	if err := LockFirm(ctx, firmID); err != nil {
		return settleTitleRow{}, err
	}
	title, err := lockTitleForSettle(ctx, firmID, titleID, input.AccountID)
	if err != nil {
		return settleTitleRow{}, err
	}
	if err := runBeforeSettle(ctx, firmID, titleID); err != nil {
		return settleTitleRow{}, err
	}

	return title, guardSettleTitle(ctx, firmID, titleID, input, title)
}

func settlementAmount(input NewSettlement) (int64, error) {
	if input.PrincipalCents <= 0 || input.AcrescimoCents < 0 || input.DescontoCents < 0 {
		return 0, httperr.Field("principal_brl", "Informe valores positivos ou zero para acréscimos e descontos.")
	}
	amount := input.PrincipalCents + input.AcrescimoCents - input.DescontoCents
	if amount <= 0 {
		return 0, httperr.Field("principal_brl", "O valor líquido da baixa deve ser maior que zero.")
	}

	return amount, nil
}

func lockTitleForSettle(ctx context.Context, firmID, titleID, accountID int64) (settleTitleRow, error) {
	snapshot, err := db.Select[int64](ctx, "SELECT category_id FROM finance_titles WHERE firm_id = ? AND id = ?", firmID, titleID)
	if err != nil || len(snapshot) == 0 {
		return settleTitleRow{}, notFoundOrErr(err)
	}
	active, err := lockSettleRefs(ctx, firmID, snapshot[0], accountID)
	if err != nil {
		return settleTitleRow{}, err
	}
	rows, err := selectSettleRow(ctx, firmID, titleID)
	if err != nil || len(rows) == 0 {
		return settleTitleRow{}, notFoundOrErr(err)
	}
	if !active || !rows[0].CategoryActive {
		return settleTitleRow{}, httperr.Field("account_id", "Selecione uma conta e categoria ativas.")
	}

	return rows[0], nil
}

func lockSettleRefs(ctx context.Context, firmID, categoryID, accountID int64) (bool, error) {
	if err := requireRow(ctx, "SELECT id FROM finance_categories WHERE firm_id = ? AND id = ? FOR SHARE", firmID, categoryID); err != nil {
		return false, err
	}

	return accountActiveShared(ctx, firmID, accountID)
}

func selectSettleRow(ctx context.Context, firmID, titleID int64) ([]settleTitleRow, error) {
	return db.Select[settleTitleRow](ctx, `SELECT t.amount_cents, t.status, t.kind, t.category_id, t.competence_month::text AS competence_month,
		c.nature, c.code AS category_code, c.active AS category_active
		FROM finance_titles t JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
		WHERE t.firm_id = ? AND t.id = ? FOR UPDATE OF t`, firmID, titleID)
}

func guardSettleTitle(ctx context.Context, firmID, titleID int64, input NewSettlement, title settleTitleRow) error {
	if input.DescontoCents > 0 {
		sucumbencia, err := exists(ctx, `SELECT 1 FROM case_fee_event_titles ft JOIN case_fee_events e ON e.firm_id = ft.firm_id AND e.id = ft.event_id
			WHERE ft.firm_id = ? AND ft.finance_title_id = ? AND e.event_kind = 'sucumbencia'`, firmID, titleID)
		if err != nil {
			return err
		}
		if sucumbencia {
			return httperr.Field("desconto_brl", "Não aplique descontos em honorários de sucumbência; os valores recíprocos devem permanecer independentes.")
		}
	}
	expected, ok := ExpectedTitleNature(title.Kind, title.CategoryCode)
	if title.Status == "cancelado" || !ok || title.Nature != expected {
		return httperr.Field("title_id", "Este título não pode receber baixa.")
	}

	return nil
}

func paidPrincipal(ctx context.Context, firmID, titleID int64) (int64, error) {
	return db.SelectOne[int64](ctx, `SELECT COALESCE(sum(principal_cents), 0)::bigint FROM finance_title_settlements
		WHERE firm_id = ? AND title_id = ? AND reversed_by_entry_id IS NULL`, firmID, titleID)
}

func bookSettlement(ctx context.Context, firmID, titleID int64, input NewSettlement, amount int64, title settleTitleRow) (int64, error) {
	paid, err := paidPrincipal(ctx, firmID, titleID)
	if err != nil {
		return 0, err
	}
	if paid+input.PrincipalCents > title.AmountCents {
		return 0, httperr.Field("principal_brl", "A baixa excede o saldo do título.")
	}
	entryID, err := insertSettlementEntry(ctx, firmID, titleID, input, amount, title)
	if err != nil {
		return 0, err
	}
	full := paid+input.PrincipalCents == title.AmountCents
	if err := recordSettlement(ctx, firmID, titleID, entryID, input, full); err != nil {
		return 0, err
	}

	return entryID, AuditTx(ctx, firmID, input.AuditUserID, "finance.title.settled", "FinanceTitle", &titleID, map[string]any{"kind": title.Kind})
}

func recordSettlement(ctx context.Context, firmID, titleID, entryID int64, input NewSettlement, full bool) error {
	settlementID, err := insertSettlementRow(ctx, firmID, titleID, entryID, input)
	if err != nil {
		return err
	}
	event := SettlementEvent{FirmID: firmID, TitleID: titleID, SettlementID: settlementID, PrincipalCents: input.PrincipalCents,
		PaidOn: input.PaidOn, MembershipID: input.CreatedBy, ActorID: input.AuditUserID, Source: input.Source, OpposingExpenseID: input.OpposingExpenseID}
	if err := runAfterSettle(ctx, event); err != nil {
		return err
	}
	if full {
		return closeCollection(ctx, firmID, titleID)
	}

	return nil
}

func insertSettlementEntry(ctx context.Context, firmID, titleID int64, input NewSettlement, amount int64, title settleTitleRow) (int64, error) {
	encrypted, err := crypt.EncryptString(ctx, "Baixa de título")
	if err != nil {
		return 0, err
	}
	direction := "entrada"
	if title.Kind == "pagar" {
		direction = "saida"
	}
	entryID, err := db.SelectOne[int64](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on,
		competence_month, description, created_by) VALUES (?, ?, ?, ?, ?, ?::date, ?::date, ?, ?) RETURNING id`,
		firmID, input.AccountID, title.CategoryID, amount, direction, input.PaidOn, title.CompetenceMonth, encrypted, input.CreatedBy)
	if err != nil {
		return 0, err
	}
	_, err = db.Exec(ctx, `INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id)
		SELECT firm_id, ?, contact_id, legal_case_id FROM finance_title_links WHERE firm_id = ? AND title_id = ?`, entryID, firmID, titleID)

	return entryID, err
}

func insertSettlementRow(ctx context.Context, firmID, titleID, entryID int64, input NewSettlement) (int64, error) {
	return db.SelectOne[int64](ctx, `INSERT INTO finance_title_settlements (firm_id, title_id, entry_id, principal_cents, acrescimo_cents,
		desconto_cents, paid_on) VALUES (?, ?, ?, ?, ?, ?, ?::date) RETURNING id`,
		firmID, titleID, entryID, input.PrincipalCents, input.AcrescimoCents, input.DescontoCents, input.PaidOn)
}

// closeCollection stops reminders and cancels queued messages of a title that was paid in full.
func closeCollection(ctx context.Context, firmID, titleID int64) error {
	if _, err := db.Exec(ctx, "UPDATE collection_outbox SET status = 'cancelado' WHERE firm_id = ? AND title_id = ? AND status = 'pendente'", firmID, titleID); err != nil {
		return err
	}
	if _, err := db.Exec(ctx, "UPDATE collection_reminders SET active = false WHERE firm_id = ? AND title_id = ? AND active = true", firmID, titleID); err != nil {
		return err
	}

	return runAfterFull(ctx, firmID, titleID)
}
