package feature_test

import (
	"strings"
	"testing"

	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestDatabaseRejectsNonOpenTitlesTruncateAndDirectOverSettlement(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	assertTitlesStartOpen(t, firm, admin)
	for _, table := range []string{"finance_titles", "finance_title_settlements"} {
		if !finFails(ctx, "TRUNCATE "+table) {
			t.Fatalf("TRUNCATE %s must be refused", table)
		}
	}
	assertDirectOverSettlementRefused(t, firm, admin)
}

func assertTitlesStartOpen(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	ctx := firm.Client.Context()
	reason, _ := crypt.EncryptString(ctx, "Cancelado")
	for _, status := range []string{"quitado", "cancelado"} {
		if !finFails(ctx, `INSERT INTO finance_titles (firm_id, kind, category_id, description, issued_on, due_on, competence_month,
			amount_cents, created_by, status, cancellation_reason_encrypted) VALUES (?, 'pagar', ?, 'invalid status', '2027-01-01', '2027-02-01',
			'2027-01-01', 100, ?, ?, ?)`, firm.Model.ID, firm.FinanceCategory("aluguel"), admin.Membership.ID, status, reason) {
			t.Fatalf("a title must start open, not %s", status)
		}
	}
}

func assertDirectOverSettlementRefused(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	ctx := firm.Client.Context()
	account := firm.FinanceAccount(admin, "DB settlement guard", 0)
	id := firm.FinanceTitle(admin, "pagar", "aluguel", 10_000, "2027-02-15")
	if _, err := firm.FinanceSettle(admin, id, account, [3]int64{6_000, 0, 0}, "2027-02-01"); err != nil {
		t.Fatal(err)
	}
	extra := firm.FinanceEntry(admin, account, "aluguel", "saida", 5_000)
	if !finFails(ctx, `INSERT INTO finance_title_settlements (firm_id, title_id, entry_id, principal_cents, acrescimo_cents, desconto_cents, paid_on)
		VALUES (?, ?, ?, 5000, 0, 0, '2027-02-02')`, firm.Model.ID, id, extra) {
		t.Fatal("a direct insert must not over-settle the title")
	}
}

func TestSettlementReversalLinkMustMatchTheExactEntry(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	account := firm.FinanceAccount(admin, "Reversal link checks", 0)
	title := firm.FinanceTitle(admin, "pagar", "aluguel", 10_000, "2027-03-01")
	entry, err := firm.FinanceSettle(admin, title, account, [3]int64{1_000, 0, 0}, "2027-02-01")
	if err != nil {
		t.Fatal(err)
	}
	settlement := finSettlementID(ctx, firm.Model.ID, entry)
	wrong := assertForeignReversalRefused(t, firm, admin, account, settlement)
	unused := firm.FinanceEntry(admin, account, "aluguel", "saida", 1_000)
	if !finFails(ctx, `INSERT INTO finance_title_settlements (firm_id, title_id, entry_id, principal_cents, acrescimo_cents, desconto_cents, paid_on,
		reversed_by_entry_id) VALUES (?, ?, ?, 1000, 0, 0, '2027-02-05', ?)`, firm.Model.ID, title, unused, wrong) {
		t.Fatal("a settlement must not be created already reversed")
	}
}

// assertForeignReversalRefused proves a settlement cannot point at an unrelated entry or reversal; it returns the reversal.
func assertForeignReversalRefused(t *testing.T, firm *tests.Firm, admin *tests.Member, account, settlement int64) int64 {
	t.Helper()
	ctx := firm.Client.Context()
	plain := firm.FinanceEntry(admin, account, "aluguel", "saida", 300)
	wrong, err := finance.ReverseEntry(ctx, firm.Model.ID, firm.FinanceEntry(admin, account, "aluguel", "saida", 400), "Correção sem vínculo a título",
		admin.Membership.ID, admin.User.ID, "2027-02-04")
	if err != nil {
		t.Fatal(err)
	}
	for _, target := range []int64{plain, wrong} {
		if !finFails(ctx, "UPDATE finance_title_settlements SET reversed_by_entry_id = ? WHERE firm_id = ? AND id = ?", target, firm.Model.ID, settlement) {
			t.Fatalf("settlement %d must not point at entry %d", settlement, target)
		}
	}

	return wrong
}

func TestCategoryAndAccountRulesAndOverdueUseTheSaoPauloDate(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	account := firm.FinanceAccount(admin, "Inativa", 0)
	id := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 5_000, "2027-03-01")
	if _, err := firm.TryFinanceTitle(admin, "receber", "aluguel", 5_000, "2027-03-01", 1); err == nil {
		t.Fatal("a receivable needs a revenue category")
	}
	finExec(t, ctx, "UPDATE finance_accounts SET active = false WHERE firm_id = ? AND id = ?", firm.Model.ID, account)
	if _, err := firm.FinanceSettle(admin, id, account, [3]int64{1_000, 0, 0}, "2027-03-01"); err == nil {
		t.Fatal("an inactive account must not receive a settlement")
	}
	assertOverdueFollowsTheLocalDate(t, firm, id)
}

func assertOverdueFollowsTheLocalDate(t *testing.T, firm *tests.Firm, id int64) {
	t.Helper()
	for at, want := range map[string]bool{"2027-03-01 23:59": false, "2027-03-02 00:01": true} {
		firm.Client.TravelTo(tests.At(t, at))
		if overdue := titleOverdue(t, firm, id); overdue != want {
			t.Fatalf("overdue at %s = %v, want %v", at, overdue, want)
		}
	}
}

func titleOverdue(t *testing.T, firm *tests.Firm, id int64) bool {
	t.Helper()
	titles, err := finance.Titles(firm.Client.Context(), firm.Model.ID, "receber")
	if err != nil {
		t.Fatal(err)
	}
	for _, title := range titles {
		if title.ID == id {
			return title.Overdue
		}
	}
	t.Fatalf("title %d not listed", id)

	return false
}

func TestTitlesRejectZeroValueInstallmentsAndIncompatibleCategories(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	if _, err := firm.TryFinanceTitle(admin, "pagar", "aluguel", 1, "2027-03-01", 2); err == nil {
		t.Fatal("two installments of one cent must be refused")
	}
	if ids, err := firm.TryFinanceTitle(admin, "pagar", "aluguel", 1, "2027-03-01", 1); err != nil || len(ids) != 1 {
		t.Fatalf("one cent in one installment: %v %v", ids, err)
	}
	if _, err := firm.TryFinanceTitle(admin, "pagar", "aluguel", 100, "2027-03-01", 61); err == nil {
		t.Fatal("61 installments must be refused")
	}
	assertIncompatibleCategories(t, firm, admin)
	assertMinimumInstallmentMessage(t, firm, admin)
}

func assertIncompatibleCategories(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	for _, kind := range []string{"pagar", "receber"} {
		for _, code := range []string{"transferencia_contas", "valores_terceiros"} {
			if _, err := firm.TryFinanceTitle(admin, kind, code, 100, "2027-03-01", 1); err == nil {
				t.Fatalf("%s must not accept the %s category", kind, code)
			}
		}
	}
}

func assertMinimumInstallmentMessage(t *testing.T, firm *tests.Firm, admin *tests.Member) {
	t.Helper()
	body := map[string]any{"kind": "pagar", "category_id": firm.FinanceCategory("aluguel"), "description": "Parcela mínima", "issued_on": "2027-01-01",
		"due_on": "2027-03-01", "competence_month": "2027-01-01", "amount_brl": "0,01", "installments": 2}
	res := tests.JSON(admin.Client()).PostJSON(titlesPath, body)
	tests.AssertValidation422(t, res, "installments")
	if !strings.Contains(string(res.Body), "O valor total deve permitir pelo menos R$ 0,01 em cada parcela.") {
		t.Fatalf("message missing: %s", res.Body)
	}
}
