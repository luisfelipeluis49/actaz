package feature_test

import (
	"strings"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/finance"
	"github.com/luisfelipeluis49/actaz/tests"
)

const hiddenCaseNumber = "4000001-11.2027.8.26.0100"

type hiddenTitle struct {
	firm     *tests.Firm
	admin    *tests.Member
	viewer   *tests.Member
	exporter *tests.Member
	contact  models.Contact
	title    int64
	account  int64
}

// seedHiddenTitle books a title tied to a sealed case that the viewer cannot open.
func seedHiddenTitle(t *testing.T) hiddenTitle {
	t.Helper()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	h := hiddenTitle{firm: firm, admin: admin, viewer: firm.UserWith("finance.view", "finance.manage"),
		exporter: firm.UserWith("finance.view", "finance.manage", "exportar.dados"), contact: firm.Contact(func(c *models.Contact) { c.Name = "Cliente confidencial" })}
	sealed := firm.SealedCase(admin, func(c *models.LegalCase) { c.Title, c.CaseNumber = "Caso confidencial", ptr(hiddenCaseNumber) })
	h.account = firm.FinanceAccount(admin, "Conta local", 0)
	h.title = firm.FinanceTitle(admin, "receber", "honorarios_contratuais", 1_000, "2027-03-01", func(n *finance.NewTitle) {
		n.ContactID, n.LegalCaseID, n.DocumentNumber = &h.contact.ID, &sealed.ID, ptr("DOC-47")
	})
	entry, err := firm.FinanceSettle(admin, h.title, h.account, [3]int64{1_000, 0, 0}, "2027-02-01")
	if err != nil {
		t.Fatal(err)
	}
	finUndo(t, firm, admin, finSettlementID(firm.Client.Context(), firm.Model.ID, entry), "2027-02-02")

	return h
}

func assertNoHiddenText(t *testing.T, label, body string) {
	t.Helper()
	for _, secret := range []string{"DOC-47", hiddenCaseNumber, "Cliente confidencial", "Estorno de baixa"} {
		if strings.Contains(body, secret) {
			t.Fatalf("%s leaks %q", label, secret)
		}
	}
}

func TestTitlePagesMaskTheHiddenCase(t *testing.T) {
	t.Parallel()
	h := seedHiddenTitle(t)
	list := h.viewer.Client().Get(titlesPath + "?kind=receber").AssertOK()
	tests.AssertInertia(t, list, "Erp/Finance/Titles", map[string]any{
		"titles.0.description": "Processo restrito", "titles.0.case_reference": "Processo restrito", "titles.0.contact_name": "Processo restrito",
	})
	list.AssertPropMissing("titles.0.legal_case_id")
	list.AssertProp("titles.0.document_number", nil)
	assertNoHiddenText(t, "titles page", string(list.Body))
	ledger := h.viewer.Client().Get(financePath).AssertOK()
	tests.AssertInertia(t, ledger, "Erp/Finance/Index", map[string]any{"entries.0.reversal_reason": "Processo restrito"})
	assertNoHiddenText(t, "ledger page", string(ledger.Body))
}

func TestTitleExportIsGatedMaskedAndFiltered(t *testing.T) {
	t.Parallel()
	h := seedHiddenTitle(t)
	tests.AssertForbidden(t, h.viewer.Client().Get(titlesPath+".csv?kind=receber"))
	csv := string(h.exporter.Client().Get(titlesPath + ".csv?kind=receber").AssertOK().Body)
	if !strings.Contains(csv, "Processo restrito") || !strings.HasPrefix(csv, "id,tipo,categoria,descricao,documento") {
		t.Fatalf("masked export lacks the restricted marker: %s", csv)
	}
	assertNoHiddenText(t, "titles csv", csv)
	filter := "?kind=receber&contact_id=" + finStr(h.contact.ID)
	h.viewer.Client().Get(titlesPath + filter).AssertOK().AssertPropMissing("titles.0.id")
	filtered := string(h.exporter.Client().Get(titlesPath + ".csv" + filter).AssertOK().Body)
	for _, line := range strings.Split(filtered, "\n") {
		if strings.HasPrefix(line, finStr(h.title)+",") {
			t.Fatalf("the hidden title survived the contact filter: %s", line)
		}
	}
}

func TestHiddenTitleActionsAnswerNotFound(t *testing.T) {
	t.Parallel()
	h := seedHiddenTitle(t)
	viewer := tests.JSON(h.viewer.Client())
	settle := map[string]any{"account_id": h.account, "principal_brl": "1,00", "acrescimo_brl": "0,00", "desconto_brl": "0,00", "paid_on": "2027-03-03"}
	viewer.PostJSON(titlesPath+"/"+finStr(h.title)+"/baixas", settle).AssertNotFound()
	viewer.PostJSON(titlesPath+"/"+finStr(h.title)+"/cancelamentos", map[string]any{"reason": "Cancelamento"}).AssertNotFound()
	entry, err := h.firm.FinanceSettle(h.admin, h.title, h.account, [3]int64{500, 0, 0}, "2027-03-02")
	if err != nil {
		t.Fatal(err)
	}
	settlement := finSettlementID(h.firm.Client.Context(), h.firm.Model.ID, entry)
	viewer.PostJSON(financePath+"/baixas/"+finStr(settlement)+"/estornos", map[string]any{}).AssertNotFound()
	ledger := h.admin.Client().Get(financePath).AssertOK()
	ledger.AssertProp("entries.0.active_title_settlement_id", float64(settlement))
}
