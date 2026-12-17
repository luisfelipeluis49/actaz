package feature_test

import (
	"github.com/luisfelipeluis49/actaz/services/finance"
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestPersonalExpensesAreBlockedForSocietiesAndAllowedForPF(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	ctx := firm.Client.Context()
	account, personal := firm.FinanceAccount(admin, "Conta", 0), firm.FinanceCategory("despesa_pessoal")
	body := finEntryBody(account, personal, nil)
	assertPersonalRefused(t, firm, admin, body, "Despesas pessoais não podem ser lançadas nos livros da sociedade.")
	finSetForm(t, ctx, firm.Model.ID, "sociedade_unipessoal", "simples_nacional")
	assertPersonalRefused(t, firm, admin, body, "adiantamento de distribuição de lucros")
	finSetForm(t, ctx, firm.Model.ID, "autonomo_pf", "carne_leao")
	admin.Client().Get(financePath).AssertOK().AssertProp("personal_expense_warning", true)
	historical := firm.FinanceEntry(admin, account, "despesa_pessoal", "saida", 100)
	finSetForm(t, ctx, firm.Model.ID, "sociedade", "simples_nacional")
	assertReversible(t, firm, admin, historical)
}

func assertPersonalRefused(t testing.TB, firm *tests.Firm, admin *tests.Member, body map[string]any, text string) {
	t.Helper()
	ctx := firm.Client.Context()
	res := tests.JSON(admin.Client()).PostJSON(financePath+"/lancamentos", body).AssertStatus(422)
	if !strings.Contains(string(res.Body), text) {
		t.Fatalf("422 body lacks %q: %s", text, res.Body)
	}
	if !finFails(ctx, `INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on,
		competence_month, description, created_by) VALUES (?, ?, ?, 100, 'saida', '2027-04-01', '2027-04-01', 'plain', ?)`,
		firm.Model.ID, body["account_id"], body["category_id"], admin.Membership.ID) {
		t.Fatal("the database must refuse a personal expense for a society")
	}
}

func assertReversible(t testing.TB, firm *tests.Firm, m *tests.Member, entry int64) {
	t.Helper()
	_, err := finance.ReverseEntry(firm.Client.Context(), firm.Model.ID, entry, "Estorno de despesa PF histórica", m.Membership.ID, m.User.ID, "2027-04-02")
	if err != nil {
		t.Fatalf("a historical PF personal expense must stay reversible: %v", err)
	}
}

func TestFinanceRoutesNeedPermissionAndHideForeignIDs(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	account := firm.FinanceAccount(admin, "Conta de RBAC", 0)
	category := firm.FinanceCategory("honorarios_contratuais")
	entry := firm.FinanceEntry(admin, account, "honorarios_contratuais", "entrada", 100)
	for _, member := range []*tests.Member{firm.Lawyer(), firm.Supervised(), firm.Staff()} {
		assertFinanceForbidden(t, member, account, category, entry)
	}
	assertForeignIDsAre404(t, firm, admin, account, category)
}

func assertFinanceForbidden(t testing.TB, member *tests.Member, account, category, entry int64) {
	t.Helper()
	c := tests.JSON(member.Client())
	for _, path := range []string{"", "/livro-caixa?from=bad&until=bad", "/livro-caixa.csv?from=bad&until=bad"} {
		c.Get(financePath + path).AssertForbidden()
	}
	for _, path := range []string{"/contas", "/categorias", "/lancamentos", "/transferencias", "/lancamentos/" + finStr(entry) + "/estornos"} {
		c.PostJSON(financePath+path, map[string]any{}).AssertForbidden()
	}
	for _, path := range []string{"/contas/" + finStr(account), "/categorias/" + finStr(category), "/configuracoes"} {
		c.PatchJSON(financePath+path, map[string]any{}).AssertForbidden()
	}
}

func assertForeignIDsAre404(t testing.TB, firm *tests.Firm, admin *tests.Member, account, category int64) {
	t.Helper()
	other := firm.Another()
	otherAdmin := other.Admin()
	otherAccount := other.FinanceAccount(otherAdmin, "Outra firma", 0)
	otherCategory := other.FinanceCategory("aluguel")
	otherEntry := other.FinanceEntry(otherAdmin, otherAccount, "honorarios_contratuais", "entrada", 100)
	otherContact, otherCase := other.Contact(), other.Case()
	c := tests.JSON(admin.Client())
	c.PatchJSON(financePath+"/contas/"+finStr(otherAccount), map[string]any{}).AssertNotFound()
	c.PatchJSON(financePath+"/categorias/"+finStr(otherCategory), map[string]any{}).AssertNotFound()
	c.PostJSON(financePath+"/lancamentos/"+finStr(otherEntry)+"/estornos", map[string]any{}).AssertNotFound()
	bad := map[string]any{"amount_brl": "1.23", "direction": "invalid", "occurred_on": "bad", "competence_month": "bad", "description": ""}
	c.PostJSON(financePath+"/lancamentos", finEntryBody(otherAccount, category, bad)).AssertNotFound()
	for key, value := range map[string]int64{"category_id": otherCategory, "contact_id": otherContact.ID, "legal_case_id": otherCase.ID} {
		c.PostJSON(financePath+"/lancamentos", finEntryBody(account, category, map[string]any{"direction": "entrada", key: value})).AssertNotFound()
	}
	c.PostJSON(financePath+"/lancamentos", finEntryBody(0, otherCategory, map[string]any{"account_id": "malformed", "amount_brl": "bad"})).AssertNotFound()
	c.PostJSON(financePath+"/transferencias", map[string]any{"from_account_id": otherAccount, "to_account_id": account, "amount_brl": "1.23", "occurred_on": "bad"}).AssertNotFound()
}
