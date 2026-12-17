package finance

import (
	"context"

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

// SettleTitle records a settlement on a finance title.
func SettleTitle(ctx context.Context, firmID, titleID int64, input NewSettlement) (int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return SettleTitleTx(ctx, firmID, titleID, input)
	})
}

// SettleTitleTx settles a title inside an active transaction.
func SettleTitleTx(ctx context.Context, firmID, titleID int64, input NewSettlement) (int64, error) {
	out, err := settleTitleTxSource(ctx, firmID, titleID, input, nil)
	if err != nil {
		return 0, err
	}
	if !out.Settled {
		return 0, httperr.Field("title_id", "Este título não pode receber baixa.")
	}

	return out.EntryID, nil
}

// SettleProviderChargeInTransaction books a provider receipt inside the caller's transaction.
func SettleProviderChargeInTransaction(ctx context.Context, firmID, titleID int64, input NewSettlement, provider ProviderSettlement) (ProviderSettlementOutcome, error) {
	return settleTitleTxSource(ctx, firmID, titleID, input, &provider)
}

func settleTitleTxSource(ctx context.Context, firmID, titleID int64, input NewSettlement, provider *ProviderSettlement) (ProviderSettlementOutcome, error) {
	amount, err := validateSettlementAmounts(input, provider)
	if err != nil {
		return ProviderSettlementOutcome{}, err
	}
	if err := LockFirm(ctx, firmID); err != nil {
		return ProviderSettlementOutcome{}, err
	}
	title, err := lockTitleForSettle(ctx, firmID, titleID, input.AccountID, provider != nil)
	if err != nil {
		return ProviderSettlementOutcome{}, err
	}
	if err := guardSucumbenciaDiscount(ctx, firmID, titleID, input.DescontoCents); err != nil {
		return ProviderSettlementOutcome{}, err
	}

	return executeSettlement(ctx, firmID, titleID, input, amount, title, provider)
}

func validateSettlementAmounts(input NewSettlement, provider *ProviderSettlement) (int64, error) {
	if input.PrincipalCents <= 0 || input.AcrescimoCents < 0 || input.DescontoCents < 0 {
		return 0, httperr.Field("principal_brl", "Informe valores positivos ou zero para acréscimos e descontos.")
	}
	amount := input.PrincipalCents + input.AcrescimoCents - input.DescontoCents
	if amount <= 0 {
		return 0, httperr.Field("principal_brl", "O valor líquido da baixa deve ser maior que zero.")
	}
	if provider != nil && (provider.NetCents < 0 || provider.NetCents > amount) {
		return 0, httperr.Field("principal_brl", "O valor líquido informado pelo provedor é inválido.")
	}

	return amount, nil
}

func lockTitleForSettle(ctx context.Context, firmID, titleID, accountID int64, isProvider bool) (settleTitleRow, error) {
	accKind, accActive, err := loadAccountForSettle(ctx, firmID, accountID)
	if err != nil {
		return settleTitleRow{}, err
	}
	rows, err := db.Select[settleTitleRow](ctx, `SELECT t.amount_cents, t.status, t.kind, t.category_id, t.competence_month::text AS competence_month,
		c.nature, c.code AS category_code, c.active AS category_active
		FROM finance_titles t JOIN finance_categories c ON c.firm_id = t.firm_id AND c.id = t.category_id
		WHERE t.firm_id = ? AND t.id = ? FOR UPDATE OF t`, firmID, titleID)
	if err != nil || len(rows) == 0 {
		return settleTitleRow{}, notFoundOrErr(err)
	}
	if !accActive || !rows[0].CategoryActive {
		return settleTitleRow{}, httperr.Field("account_id", "Selecione uma conta e categoria ativas.")
	}
	if isProvider && accKind != "banco" {
		return settleTitleRow{}, httperr.Field("account_id", "Selecione uma conta bancária ativa.")
	}

	return rows[0], nil
}

func loadAccountForSettle(ctx context.Context, firmID, accountID int64) (string, bool, error) {
	type accRow struct {
		Kind   string `db:"kind"`
		Active bool   `db:"active"`
	}
	rows, err := db.Select[accRow](ctx, "SELECT kind, active FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, accountID)
	if err != nil || len(rows) == 0 {
		return "", false, notFoundOrErr(err)
	}

	return rows[0].Kind, rows[0].Active, nil
}

func guardSucumbenciaDiscount(ctx context.Context, firmID, titleID, descontoCents int64) error {
	if descontoCents <= 0 {
		return nil
	}
	type boolRow struct {
		Yes bool `db:"yes"`
	}
	rows, err := db.Select[boolRow](ctx, `SELECT EXISTS(SELECT 1 FROM case_fee_event_titles ft JOIN case_fee_events e ON e.firm_id = ft.firm_id AND e.id = ft.event_id
		WHERE ft.firm_id = ? AND ft.finance_title_id = ? AND e.event_kind = 'sucumbencia') AS yes`, firmID, titleID)
	if err != nil {
		return err
	}
	if len(rows) > 0 && rows[0].Yes {
		return httperr.Field("desconto_brl", "Não aplique descontos em honorários de sucumbência; os valores recíprocos devem permanecer independentes.")
	}

	return nil
}

func executeSettlement(ctx context.Context, firmID, titleID int64, input NewSettlement, amount int64, title settleTitleRow, provider *ProviderSettlement) (ProviderSettlementOutcome, error) {
	if out, done, err := checkProviderPreconditions(ctx, firmID, titleID, title, provider); done || err != nil {
		return out, err
	}
	if err := validateTitleSettleable(ctx, firmID, titleID, input.PrincipalCents, title, provider != nil); err != nil {
		if provider != nil {
			return ProviderSettlementOutcome{RequiresReconciliation: true}, nil
		}

		return ProviderSettlementOutcome{}, err
	}

	return bookSettlementEntries(ctx, firmID, titleID, input, amount, title, provider)
}

func checkProviderPreconditions(ctx context.Context, firmID, titleID int64, title settleTitleRow, provider *ProviderSettlement) (ProviderSettlementOutcome, bool, error) {
	if provider == nil {
		return ProviderSettlementOutcome{}, false, nil
	}
	status, err := lockChargeStatus(ctx, firmID, titleID, provider.ChargeID)
	if err != nil {
		return ProviderSettlementOutcome{}, true, err
	}
	if entryID, ok, err := existingProviderEntry(ctx, firmID, provider.Provider, provider.ProviderPaymentID); ok || err != nil {
		return ProviderSettlementOutcome{Settled: true, EntryID: entryID}, true, err
	}
	if status == "cancelado" || status == "cancelamento_pendente" || status == "pago_apos_cancelamento" {
		return ProviderSettlementOutcome{RequiresReconciliation: true, LateAfterCancellation: true}, true, nil
	}
	if status == "recebido" || status == "pago_simulado" || status == "refundado" || status == "requer_conciliacao" {
		return ProviderSettlementOutcome{RequiresReconciliation: true}, true, nil
	}
	if title.Kind != "receber" || (title.Status != "aberto" && title.Status != "parcial") {
		return ProviderSettlementOutcome{RequiresReconciliation: true}, true, nil
	}

	return ProviderSettlementOutcome{}, false, nil
}

func lockChargeStatus(ctx context.Context, firmID, titleID, chargeID int64) (string, error) {
	type stRow struct {
		Status string `db:"status"`
	}
	rows, err := db.Select[stRow](ctx, "SELECT status FROM finance_charges WHERE firm_id = ? AND id = ? AND title_id = ? FOR UPDATE", firmID, chargeID, titleID)
	if err != nil || len(rows) == 0 {
		return "", notFoundOrErr(err)
	}

	return rows[0].Status, nil
}

func existingProviderEntry(ctx context.Context, firmID int64, providerName, paymentID string) (int64, bool, error) {
	type idRow struct {
		EntryID int64 `db:"entry_id"`
	}
	rows, err := db.Select[idRow](ctx, "SELECT entry_id FROM finance_charge_settlements WHERE firm_id = ? AND provider = ? AND provider_payment_id = ? AND kind = 'receipt'",
		firmID, providerName, paymentID)
	if err != nil || len(rows) == 0 {
		return 0, false, err
	}

	return rows[0].EntryID, true, nil
}

func validateTitleSettleable(ctx context.Context, firmID, titleID, principal int64, title settleTitleRow, isProvider bool) error {
	expected, ok := ExpectedTitleNature(title.Kind, title.CategoryCode)
	if title.Status == "cancelado" || !ok || title.Nature != expected {
		return httperr.Field("title_id", "Este título não pode receber baixa.")
	}
	paid, err := paidPrincipalCents(ctx, firmID, titleID)
	if err != nil {
		return err
	}
	if paid+principal > title.AmountCents {
		if isProvider {
			return httperr.Field("title_id", "conciliacao")
		}

		return httperr.Field("principal_brl", "A baixa excede o saldo do título.")
	}

	return nil
}

func paidPrincipalCents(ctx context.Context, firmID, titleID int64) (int64, error) {
	type sumRow struct {
		Paid int64 `db:"paid"`
	}
	rows, err := db.Select[sumRow](ctx, "SELECT COALESCE(sum(principal_cents), 0)::bigint AS paid FROM finance_title_settlements WHERE firm_id = ? AND title_id = ? AND reversed_by_entry_id IS NULL",
		firmID, titleID)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0].Paid, nil
}

func bookSettlementEntries(ctx context.Context, firmID, titleID int64, input NewSettlement, amount int64, title settleTitleRow, provider *ProviderSettlement) (ProviderSettlementOutcome, error) {
	dir := "entrada"
	if title.Kind == "pagar" {
		dir = "saida"
	}
	entryID, err := insertSettlementEntry(ctx, firmID, titleID, input, amount, dir, title)
	if err != nil {
		return ProviderSettlementOutcome{}, err
	}
	if err := insertSettlementRow(ctx, firmID, titleID, entryID, input); err != nil {
		return ProviderSettlementOutcome{}, err
	}
	if hooks.OnSettle != nil {
		if err := hooks.OnSettle(ctx, firmID, titleID, input.PaidOn, input.CreatedBy, input.AuditUserID); err != nil {
			return ProviderSettlementOutcome{}, err
		}
	}
	if err := recordProviderChargeSettlement(ctx, firmID, input, amount, entryID, title, provider); err != nil {
		return ProviderSettlementOutcome{}, err
	}

	return ProviderSettlementOutcome{Settled: true, EntryID: entryID}, nil
}

func insertSettlementEntry(ctx context.Context, firmID, titleID int64, input NewSettlement, amount int64, dir string, title settleTitleRow) (int64, error) {
	encrypted, err := encryptString(ctx, "Baixa de título")
	if err != nil {
		return 0, err
	}
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by)
		VALUES (?, ?, ?, ?, ?, ?::date, ?::date, ?, ?) RETURNING id`,
		firmID, input.AccountID, title.CategoryID, amount, dir, input.PaidOn, title.CompetenceMonth, encrypted, input.CreatedBy)
	if err != nil || len(rows) == 0 {
		return 0, err
	}
	if err := copyTitleLinksToEntry(ctx, firmID, titleID, rows[0].ID); err != nil {
		return 0, err
	}

	return rows[0].ID, nil
}

func copyTitleLinksToEntry(ctx context.Context, firmID, titleID, entryID int64) error {
	type linkRow struct {
		ContactID   *int64 `db:"contact_id"`
		LegalCaseID *int64 `db:"legal_case_id"`
	}
	rows, err := db.Select[linkRow](ctx, "SELECT contact_id, legal_case_id FROM finance_title_links WHERE firm_id = ? AND title_id = ?", firmID, titleID)
	if err != nil || len(rows) == 0 {
		return err
	}
	_, err = db.Exec(ctx, "INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id) VALUES (?, ?, ?, ?)",
		firmID, entryID, rows[0].ContactID, rows[0].LegalCaseID)

	return err
}

func insertSettlementRow(ctx context.Context, firmID, titleID, entryID int64, input NewSettlement) error {
	_, err := db.Exec(ctx, `INSERT INTO finance_title_settlements (firm_id, title_id, entry_id, principal_cents, acrescimo_cents, desconto_cents, paid_on)
		VALUES (?, ?, ?, ?, ?, ?, ?::date)`,
		firmID, titleID, entryID, input.PrincipalCents, input.AcrescimoCents, input.DescontoCents, input.PaidOn)

	return err
}

func recordProviderChargeSettlement(ctx context.Context, firmID int64, input NewSettlement, amount, entryID int64, title settleTitleRow, provider *ProviderSettlement) error {
	if provider == nil {
		return nil
	}
	if _, err := db.Exec(ctx, `INSERT INTO finance_charge_settlements (firm_id, charge_id, provider, provider_payment_id, kind, entry_id)
		VALUES (?, ?, ?, ?, 'receipt', ?)`, firmID, provider.ChargeID, provider.Provider, provider.ProviderPaymentID, entryID); err != nil {
		return err
	}
	feeCents := amount - provider.NetCents
	if feeCents <= 0 {
		return nil
	}

	return insertProviderFeeEntry(ctx, firmID, input, feeCents, title, provider)
}

func insertProviderFeeEntry(ctx context.Context, firmID int64, input NewSettlement, feeCents int64, title settleTitleRow, provider *ProviderSettlement) error {
	type idRow struct {
		ID int64 `db:"id"`
	}
	cats, err := db.Select[idRow](ctx, "SELECT id FROM finance_categories WHERE firm_id = ? AND code = 'tarifas_bancarias' AND nature = 'despesa' AND active = TRUE", firmID)
	if err != nil || len(cats) == 0 {
		return err
	}
	desc, err := encryptString(ctx, "Tarifa bancária — cobrança via provedor")
	if err != nil {
		return err
	}
	entries, err := db.Select[idRow](ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by)
		VALUES (?, ?, ?, ?, 'saida', ?::date, ?::date, ?, ?) RETURNING id`,
		firmID, input.AccountID, cats[0].ID, feeCents, input.PaidOn, title.CompetenceMonth, desc, input.CreatedBy)
	if err != nil || len(entries) == 0 {
		return err
	}
	_, err = db.Exec(ctx, `INSERT INTO finance_charge_settlements (firm_id, charge_id, provider, provider_payment_id, kind, entry_id)
		VALUES (?, ?, ?, ?, 'fee', ?)`, firmID, provider.ChargeID, provider.Provider, provider.ProviderPaymentID, entries[0].ID)

	return err
}
