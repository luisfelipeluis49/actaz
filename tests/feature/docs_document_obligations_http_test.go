package feature_test

import (
	"fmt"
	"net/http"
	"net/url"
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestObligationsPageNeedsMembershipAndCreationNeedsPermission(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	colab := firm.Staff()
	outsider := models.User{Name: "Sem vínculo", Email: tests.Unique("sem-vinculo-68") + "@example.com", Password: "password"}
	tests.Insert(t, firm.Client, &outsider)

	firm.Client.WithoutRedirects().Get(obligationsPath).AssertRedirect("/login")
	firm.Client.ActingAs(&outsider).Get(obligationsPath).AssertForbidden()
	colab.Client().Post(obligationsPath, obCreateForm("Procuração", "2027-03-10")).AssertForbidden()
}

func TestAdministratorCreatesListsAndExportsObligations(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()

	admin.Client().WithoutRedirects().Post(obligationsPath, obCreateForm(`=HYPERLINK("x")`, "2027-03-10")).AssertFound()
	resp := admin.Client().Get(obligationsPath).AssertOK()
	tests.AssertInertia(t, resp, "Erp/Law/Vencimentos/Index", map[string]any{"total": 1})
	admin.Client().Get(obligationsPath+"/exportar.csv").AssertOK().
		AssertHeaderContains("Content-Type", "text/csv").
		AssertHeader("Cache-Control", "private, no-store")
}

func TestForeignObligationsAre404AndStaleTabsGet409(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	foreign := firm.Another()
	admin := firm.Admin()
	foreignID := addObligation(t, foreign, foreign.Admin(), "Outra firma", "2027-03-10", nil, nil)
	ownID := addObligation(t, firm, admin, "Própria firma", "2027-03-10", &admin.User.ID, nil)

	admin.Client().Post(fmt.Sprintf("%s/%d/acao", obligationsPath, foreignID), url.Values{
		"action": {"cumprida"}, "revision": {"1"}, "reason": {""}, "next_due_on": {""},
	}).AssertNotFound()

	admin.Client().Post(fmt.Sprintf("%s/%d/acao", obligationsPath, ownID), url.Values{
		"action": {"cumprida"}, "revision": {"99"}, "reason": {""}, "next_due_on": {""},
	}).AssertStatus(http.StatusConflict)
}
