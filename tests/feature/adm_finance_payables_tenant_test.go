package feature_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func validTitleBody(category, account int64) map[string]any {
	return map[string]any{"kind": "receber", "category_id": category, "default_account_id": account, "description": "teste", "issued_on": "2027-01-01",
		"due_on": "2027-03-01", "competence_month": "2027-01-01", "amount_brl": "1,00", "installments": 1}
}

func TestTitleRoutesHideForeignIDs(t *testing.T) {
	t.Parallel()
	firm, other := tests.NewFirm(t), tests.NewFirm(t)
	admin, foreignAdmin := firm.Admin(), other.Admin()
	category, account := firm.FinanceCategory("honorarios_contratuais"), firm.FinanceAccount(admin, "Conta local", 0)
	foreign := map[string]int64{
		"category_id": other.FinanceCategory("aluguel"), "default_account_id": other.FinanceAccount(foreignAdmin, "Conta estrangeira", 0),
		"contact_id": other.Contact().ID, "legal_case_id": other.Case().ID,
	}
	for key, id := range foreign {
		body := validTitleBody(category, account)
		body[key] = id
		tests.JSON(admin.Client()).PostJSON(titlesPath, body).AssertNotFound()
	}
	tests.JSON(admin.Client()).PostJSON(titlesPath, map[string]any{"kind": "invalido", "category_id": foreign["category_id"]}).AssertNotFound()
	for _, path := range []string{titlesPath, titlesPath + ".csv"} {
		admin.Client().Get(path + "?kind=invalido&category_id=" + finStr(foreign["category_id"])).AssertNotFound()
	}
	assertForeignSettlementTargets(t, firm, other, admin, foreignAdmin)
}

func assertForeignSettlementTargets(t *testing.T, firm, other *tests.Firm, admin, foreignAdmin *tests.Member) {
	t.Helper()
	local := firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 2_000, "2027-04-01")
	body := map[string]any{"account_id": other.FinanceAccount(foreignAdmin, "Conta estrangeira 2", 0), "principal_brl": "1,00",
		"acrescimo_brl": "0,00", "desconto_brl": "0,00", "paid_on": "2027-03-01"}
	tests.JSON(admin.Client()).PostJSON(titlesPath+"/"+finStr(local)+"/baixas", body).AssertNotFound()
	foreignTitle := other.FinanceTitle(foreignAdmin, "receber", "honorarios_contratuais", 500, "2027-03-01")
	tests.JSON(admin.Client()).PostJSON(titlesPath+"/"+finStr(foreignTitle)+"/baixas", map[string]any{}).AssertNotFound()
	tests.JSON(admin.Client()).PostJSON(titlesPath+"/"+finStr(foreignTitle)+"/cancelamentos", map[string]any{"reason": "x"}).AssertNotFound()
	entry, err := other.FinanceSettle(foreignAdmin, foreignTitle, other.FinanceAccount(foreignAdmin, "Conta estrangeira 3", 0), [3]int64{500, 0, 0}, "2027-03-02")
	if err != nil {
		t.Fatal(err)
	}
	settlement := finSettlementID(other.Client.Context(), other.Model.ID, entry)
	tests.JSON(admin.Client()).PostJSON(financePath+"/baixas/"+finStr(settlement)+"/estornos", map[string]any{}).AssertNotFound()
}

func TestHiddenCaseBlocksTitleCreationBeforeValidation(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	viewer := firm.UserWith("finance.view", "finance.manage")
	sealed := firm.SealedCase(firm.Admin(), func(c *models.LegalCase) { c.Title = "Caso oculto" })
	body := map[string]any{"kind": "receber", "category_id": firm.FinanceCategory("honorarios_contratuais"), "description": "não pode",
		"issued_on": "bad", "due_on": "bad", "competence_month": "bad", "amount_brl": "bad", "installments": 1, "legal_case_id": sealed.ID}
	tests.JSON(viewer.Client()).PostJSON(titlesPath, body).AssertNotFound()
}

func TestTitleRoutesNeedFinancePermissions(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	blind := firm.UserWith("law.cases.view")
	tests.AssertForbidden(t, blind.Client().Get(titlesPath))
	tests.AssertForbidden(t, tests.JSON(blind.Client()).PostJSON(titlesPath, map[string]any{}))
	created := admin.Client().WithoutRedirects().PostJSON(titlesPath, map[string]any{"kind": "pagar", "category_id": firm.FinanceCategory("aluguel"),
		"description": "Criado pela rota", "issued_on": "2027-01-01", "due_on": "2027-05-01", "competence_month": "2027-01-01", "amount_brl": "12,34", "installments": 1})
	finRedirected(t, created)
	if finInt(firm.Client.Context(), "SELECT count(*) FROM finance_titles WHERE firm_id = ? AND amount_cents = 1234", firm.Model.ID) != 1 {
		t.Fatal("the route must create the title")
	}
}
