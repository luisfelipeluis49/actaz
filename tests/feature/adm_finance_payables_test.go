package feature_test

import (
	"strings"
	"testing"

	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestInstallmentsSplitRemainderFirstAndFollowCC132Months(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	ids, err := firm.TryFinanceTitle(admin, "pagar", "aluguel", 100_000, "2027-01-31", 3)
	if err != nil {
		t.Fatal(err)
	}
	group := "(SELECT installment_group_id FROM finance_titles WHERE id = ?)"
	amounts := finRowsOf(ctx, "SELECT amount_cents::text FROM finance_titles WHERE firm_id = ? AND installment_group_id = "+group+" ORDER BY installment_index", firm.Model.ID, ids[0])
	dues := finRowsOf(ctx, "SELECT due_on::text FROM finance_titles WHERE firm_id = ? AND installment_group_id = "+group+" ORDER BY installment_index", firm.Model.ID, ids[0])
	if strings.Join(amounts, ",") != "33334,33333,33333" || strings.Join(dues, ",") != "2027-01-31,2027-03-01,2027-04-01" {
		t.Fatalf("installments = %v %v", amounts, dues)
	}
	totals := finRowsOf(ctx, "SELECT installment_total::text FROM finance_titles WHERE firm_id = ? AND installment_group_id = "+group, firm.Model.ID, ids[0])
	if strings.Join(totals, ",") != "3,3,3" {
		t.Fatalf("installment totals = %v", totals)
	}
}

func TestPartialAndFullSettlementTrackStatusAndUndoReopens(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	account := firm.FinanceAccount(admin, "Baixas", 0)
	id := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 10_000, "2027-02-15")
	first := assertPartialSettlement(t, firm, admin, id, account)
	second, err := firm.FinanceSettle(admin, id, account, [3]int64{6_000, 0, 0}, "2027-02-02")
	if err != nil || finTitleStatus(ctx, firm.Model.ID, id) != "quitado" {
		t.Fatalf("full settlement: %v %s", err, finTitleStatus(ctx, firm.Model.ID, id))
	}
	assertSettledTitleIsLocked(t, firm, admin, id)
	assertUndoReopens(t, firm, admin, id, [2]int64{second, first})
}

func assertPartialSettlement(t *testing.T, firm *tests.Firm, admin *tests.Member, id, account int64) int64 {
	t.Helper()
	ctx := firm.Client.Context()
	first, err := firm.FinanceSettle(admin, id, account, [3]int64{4_000, 500, 100}, "2027-02-01")
	if err != nil {
		t.Fatal(err)
	}
	meta := strings.ReplaceAll(finString(ctx, "SELECT metadata::text FROM activity_log WHERE firm_id = ? AND action = 'finance.title.settled' AND subject_id = ?", firm.Model.ID, id), " ", "")
	if meta != `{"kind":"receber"}` || finTitleStatus(ctx, firm.Model.ID, id) != "parcial" ||
		finInt(ctx, "SELECT amount_cents FROM finance_entries WHERE id = ?", first) != 4_400 {
		t.Fatalf("partial settlement: audit %s status %s", meta, finTitleStatus(ctx, firm.Model.ID, id))
	}

	return first
}

func assertUndoReopens(t *testing.T, firm *tests.Firm, admin *tests.Member, id int64, entries [2]int64) {
	t.Helper()
	ctx := firm.Client.Context()
	for i, want := range []string{"parcial", "aberto"} {
		finUndo(t, firm, admin, finSettlementID(ctx, firm.Model.ID, entries[i]), "2027-02-03")
		if got := finTitleStatus(ctx, firm.Model.ID, id); got != want {
			t.Fatalf("after undo %d status = %s, want %s", i+1, got, want)
		}
	}
}

func assertSettledTitleIsLocked(t *testing.T, firm *tests.Firm, admin *tests.Member, id int64) {
	t.Helper()
	ctx := firm.Client.Context()
	if !finFails(ctx, "UPDATE finance_titles SET status = 'parcial' WHERE firm_id = ? AND id = ?", firm.Model.ID, id) {
		t.Fatal("a paid title must not be reopened by a direct update")
	}
	for _, reason := range []string{"não deve cancelar", "  "} {
		if finance.CancelTitle(ctx, firm.Model.ID, id, reason, admin.User.ID) == nil {
			t.Fatalf("a paid title must not be cancelled (%q)", reason)
		}
	}
}

func settledAndUndoneTitle(t *testing.T, firm *tests.Firm, admin *tests.Member) int64 {
	t.Helper()
	id := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 10_000, "2027-02-15")
	entry, err := firm.FinanceSettle(admin, id, firm.FinanceAccount(admin, "Conta", 0), [3]int64{10_000, 0, 0}, "2027-02-01")
	if err != nil {
		t.Fatal(err)
	}
	finUndo(t, firm, admin, finSettlementID(firm.Client.Context(), firm.Model.ID, entry), "2027-02-02")

	return id
}

func TestCancelledTitlesKeepTheirReasonEncryptedAndAreImmutable(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	id := settledAndUndoneTitle(t, firm, admin)
	if err := finance.CancelTitle(ctx, firm.Model.ID, id, "Contrato encerrado", admin.User.ID); err != nil {
		t.Fatal(err)
	}
	meta := strings.ReplaceAll(finString(ctx, "SELECT metadata::text FROM activity_log WHERE firm_id = ? AND action = 'finance.title.cancelled' AND subject_id = ?", firm.Model.ID, id), " ", "")
	stored := finString(ctx, "SELECT cancellation_reason_encrypted FROM finance_titles WHERE id = ?", id)
	if text, err := crypt.DecryptString(ctx, stored); meta != `{"kind":"receber"}` || err != nil || text != "Contrato encerrado" {
		t.Fatalf("cancellation audit %s reason %q %v", meta, text, err)
	}
	assertTitleRowsAreImmutable(t, firm, admin, id)
}

func assertTitleRowsAreImmutable(t *testing.T, firm *tests.Firm, admin *tests.Member, id int64) {
	t.Helper()
	ctx, other := firm.Client.Context(), firm.Another().Model.ID
	for _, query := range []string{
		"DELETE FROM finance_titles WHERE firm_id = ? AND id = ?",
		"UPDATE finance_titles SET amount_cents = 1 WHERE firm_id = ? AND id = ?",
		"UPDATE finance_titles SET kind = 'pagar' WHERE firm_id = ? AND id = ?",
	} {
		if !finFails(ctx, query, firm.Model.ID, id) {
			t.Fatalf("%s must be refused", query)
		}
	}
	if !finFails(ctx, "UPDATE finance_titles SET firm_id = ? WHERE firm_id = ? AND id = ?", other, firm.Model.ID, id) {
		t.Fatal("a title must not change firm")
	}
	plain := firm.FinanceTitle(admin, "pagar", "aluguel", 100, "2027-05-01")
	if !finFails(ctx, "DELETE FROM finance_titles WHERE firm_id = ? AND id = ?", firm.Model.ID, plain) {
		t.Fatal("even an untouched title must not be deleted")
	}
}

func TestSettlementRejectsNonPositiveNetAmount(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	account := firm.FinanceAccount(admin, "Baixa líquida", 0)
	id := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 1_000, "2027-03-01")
	if _, err := firm.FinanceSettle(admin, id, account, [3]int64{1_000, 0, 1_000}, "2027-02-01"); err == nil {
		t.Fatal("a settlement whose discount cancels the principal must be refused")
	}
}

func TestOverSettlementIsRejectedForTheSecondRequest(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	account := firm.FinanceAccount(admin, "Concorrência", 0)
	id := firm.FinanceTitle(admin, "pagar", "aluguel", 10_000, "2027-02-15")
	_, first := firm.FinanceSettle(admin, id, account, [3]int64{6_000, 0, 0}, "2027-02-01")
	_, second := firm.FinanceSettle(admin, id, account, [3]int64{6_000, 0, 0}, "2027-02-01")
	if first != nil || second == nil || finPaid(firm.Client.Context(), firm.Model.ID, id) != 6_000 {
		t.Fatalf("settlements = %v / %v, paid %d", first, second, finPaid(firm.Client.Context(), firm.Model.ID, id))
	}
}
