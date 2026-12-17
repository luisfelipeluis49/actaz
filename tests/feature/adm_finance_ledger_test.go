package feature_test

import (
	"context"
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestEntriesAreAppendOnlyAndReverseOnce(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	lawyer := firm.Lawyer()
	ctx := firm.Client.Context()
	account := firm.FinanceAccount(lawyer, "Conta principal", 0)
	id := firm.FinanceEntry(lawyer, account, "honorarios_contratuais", "entrada", 2500)
	if !finFails(ctx, "UPDATE finance_entries SET description = 'alterado' WHERE firm_id = ? AND id = ?", firm.Model.ID, id) {
		t.Fatal("an entry must not be updated")
	}
	if !finFails(ctx, "DELETE FROM finance_entries WHERE firm_id = ? AND id = ?", firm.Model.ID, id) {
		t.Fatal("an entry must not be deleted")
	}
	if !finFails(ctx, "TRUNCATE finance_entries") {
		t.Fatal("finance_entries must not be truncated")
	}
	assertReverseOnce(t, firm, lawyer, id)
}

func assertReverseOnce(t testing.TB, firm *tests.Firm, m *tests.Member, id int64) {
	t.Helper()
	ctx, firmID := firm.Client.Context(), firm.Model.ID
	reversal, err := finance.ReverseEntry(ctx, firmID, id, "Lançamento incorreto", m.Membership.ID, m.User.ID, "2027-04-03")
	if err != nil {
		t.Fatal(err)
	}
	if got := finString(ctx, "SELECT direction FROM finance_entries WHERE firm_id = ? AND id = ?", firmID, reversal); got != "saida" {
		t.Fatalf("reversal direction = %q", got)
	}
	if _, err := finance.ReverseEntry(ctx, firmID, id, "Segundo estorno", m.Membership.ID, m.User.ID, "2027-04-04"); err == nil {
		t.Fatal("a second reversal must be refused")
	}
}

func TestTransferIsAtomicAndBalancesUseIntegerCents(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	lawyer := firm.Lawyer()
	ctx := firm.Client.Context()
	from, to := firm.FinanceAccount(lawyer, "Origem", 75_000), firm.FinanceAccount(lawyer, "Destino", 2_500)
	const amount = int64(999_999_999_999)
	firm.FinanceEntry(lawyer, from, "honorarios_contratuais", "entrada", amount)
	group := bookTransfer(t, firm, lawyer, from, to)
	if got := finBalance(ctx, firm.Model.ID, from); got != 75_000+amount-50_000 {
		t.Fatalf("origin balance = %d", got)
	}
	assertOneSidedTransferRefused(t, firm, lawyer, from)
	assertTransferAudit(t, firm, group)
	assertTransferReversal(t, firm, lawyer, group, from, to, 75_000+amount)
}

func bookTransfer(t testing.TB, firm *tests.Firm, m *tests.Member, from, to int64) string {
	t.Helper()
	group, err := finance.Transfer(firm.Client.Context(), firm.Model.ID, finance.NewTransfer{
		FromAccount: from, ToAccount: to, AmountCents: 50_000, OccurredOn: "2027-04-02", CompetenceMonth: "2027-04-01",
		Description: "Mover saldo", CreatedBy: m.Membership.ID, AuditUserID: m.User.ID,
	})
	if err != nil {
		t.Fatal(err)
	}

	return group
}

func assertOneSidedTransferRefused(t testing.TB, firm *tests.Firm, m *tests.Member, from int64) {
	t.Helper()
	ctx := firm.Client.Context()
	category := firm.FinanceCategory("transferencia_contas")
	err := db.Transaction(ctx, func(ctx context.Context) error {
		finExec(t, ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on,
			competence_month, description, created_by, transfer_group_id)
			VALUES (?, ?, ?, 10, 'saida', '2027-04-03', '2027-04-01', 'Lado único', ?, gen_random_uuid())`,
			firm.Model.ID, from, category, m.Membership.ID)
		_, err := db.Exec(ctx, "SET CONSTRAINTS finance_transfer_group_check IMMEDIATE")

		return err
	})
	if err == nil {
		t.Fatal("a one-sided transfer group must be refused")
	}
	if n := finInt(ctx, "SELECT count(*) FROM finance_entries WHERE firm_id = ? AND transfer_group_id IS NOT NULL", firm.Model.ID); n != 2 {
		t.Fatalf("transfer rows after rollback = %d", n)
	}
}

func assertTransferAudit(t testing.TB, firm *tests.Firm, group string) {
	t.Helper()
	ctx := firm.Client.Context()
	key := finString(ctx, "SELECT subject_key FROM activity_log WHERE firm_id = ? AND action = 'finance.transfer.created'", firm.Model.ID)
	meta := finString(ctx, "SELECT metadata::text FROM activity_log WHERE firm_id = ? AND action = 'finance.transfer.created'", firm.Model.ID)
	if key != group || strings.ReplaceAll(meta, " ", "") != `{"kind":"transferencia"}` {
		t.Fatalf("transfer audit = %q %s", key, meta)
	}
}

func reverseTransferSide(t testing.TB, firm *tests.Firm, m *tests.Member, entry int64) {
	t.Helper()
	ctx, firmID := firm.Client.Context(), firm.Model.ID
	reversal, err := finance.ReverseEntry(ctx, firmID, entry, "Estornar transferência", m.Membership.ID, m.User.ID, "2027-04-04")
	if err != nil {
		t.Fatal(err)
	}
	subject := finInt(ctx, "SELECT subject_id FROM activity_log WHERE firm_id = ? AND action = 'finance.entry.reversed'", firmID)
	if subject != reversal {
		t.Fatalf("reversal audit subject = %d, want %d", subject, reversal)
	}
}

func assertTransferReversal(t testing.TB, firm *tests.Firm, m *tests.Member, group string, from, to, restored int64) {
	t.Helper()
	ctx, firmID := firm.Client.Context(), firm.Model.ID
	side := func(account int64) int64 {
		return finInt(ctx, "SELECT id FROM finance_entries WHERE firm_id = ? AND transfer_group_id::text = ? AND account_id = ?", firmID, group, account)
	}
	reverseTransferSide(t, firm, m, side(from))
	if _, err := finance.ReverseEntry(ctx, firmID, side(to), "Segundo estorno", m.Membership.ID, m.User.ID, "2027-04-05"); err == nil {
		t.Fatal("the other side of a reversed transfer must be refused")
	}
	if got := finBalance(ctx, firmID, from); got != restored {
		t.Fatalf("restored balance = %d, want %d", got, restored)
	}
}
