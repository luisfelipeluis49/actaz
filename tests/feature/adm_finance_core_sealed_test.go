package feature_test

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const finSealedNumber = "3000001-22.2027.8.26.0100"

func TestFinanceLinksObeySealedCaseVisibility(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	viewer := firm.UserWith("finance.view", "finance.manage")
	sealed := firm.SealedCase(admin, func(c *models.LegalCase) {
		c.Title, c.CaseNumber = "Título sigiloso de teste", ptr(finSealedNumber)
	})
	account, category := firm.FinanceAccount(admin, "Conta sigilosa", 0), firm.FinanceCategory("honorarios_contratuais")
	body := finEntryBody(account, category, map[string]any{
		"amount_brl": "12,34", "direction": "entrada", "description": "Caso " + finSealedNumber, "legal_case_id": sealed.ID,
	})
	finRedirected(t, admin.Client().WithoutRedirects().PostJSON(financePath+"/lancamentos", body))
	views := finInt(firm.Client.Context(), `SELECT count(*) FROM sealed_case_views WHERE firm_id = ? AND legal_case_id = ? AND user_id = ?
		AND surface = 'finance_entry_link'`, firm.Model.ID, sealed.ID, admin.User.ID)
	if views != 1 {
		t.Fatalf("finance_entry_link views = %d", views)
	}
	assertSealedHidden(t, firm, admin, viewer, sealed.ID, body)
}

func assertSealedHidden(t *testing.T, firm *tests.Firm, admin, viewer *tests.Member, caseID int64, body map[string]any) {
	t.Helper()
	ctx := firm.Client.Context()
	finExec(t, ctx, "DELETE FROM case_members WHERE firm_id = ? AND legal_case_id = ? AND user_id = ?", firm.Model.ID, caseID, admin.User.ID)
	finExec(t, ctx, `DELETE FROM profile_permission WHERE profile_id = ? AND permission_id = (SELECT id FROM permissions WHERE key = 'law.cases.all.view')`, admin.Profile.ID)
	denied := finEntryBody(body["account_id"].(int64), body["category_id"].(int64), map[string]any{"direction": "entrada", "legal_case_id": caseID})
	tests.JSON(viewer.Client()).PostJSON(financePath+"/lancamentos", denied).AssertNotFound()
	for _, id := range []int64{caseID, 1 << 62} {
		malformed := map[string]any{"amount_brl": "not money", "direction": "invalid", "occurred_on": "bad", "competence_month": "bad", "description": "", "legal_case_id": id}
		tests.JSON(viewer.Client()).PostJSON(financePath+"/lancamentos", finEntryBody(body["account_id"].(int64), body["category_id"].(int64), malformed)).AssertNotFound()
	}
	page := admin.Client().Get(financePath).AssertOK()
	tests.AssertInertia(t, page, "Erp/Finance/Index", map[string]any{"entries.0.case_reference": "Processo restrito", "entries.0.description": "Processo restrito"})
	page.AssertPropMissing("entries.0.legal_case_id")
	assertNoSealedText(t, string(page.Body), string(admin.Client().Get(financePath+"/livro-caixa.csv?from=2027-04&until=2027-04").AssertOK().Body))
}

func assertNoSealedText(t *testing.T, texts ...string) {
	t.Helper()
	for _, text := range texts {
		if strings.Contains(text, finSealedNumber) || strings.Contains(text, "Título sigiloso de teste") {
			t.Fatal("sealed case text leaked into a finance response")
		}
	}
}
