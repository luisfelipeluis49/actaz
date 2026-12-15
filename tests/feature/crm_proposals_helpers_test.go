package feature_test

import (
	"fmt"
	"maps"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/fees"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	propMinimumsPath  = "/erp/crm/propostas/tabela-seccional"
	propTemplatesPath = "/erp/crm/propostas/modelos"
)

type proposalEnv struct {
	firm         *tests.Firm
	admin        *tests.Member
	collaborator *tests.Member
	supervised   *tests.Member
	opp          models.Opportunity
}

func newProposalEnv(t *testing.T, with ...laraveltest.Option) proposalEnv {
	t.Helper()
	firm := tests.NewFirm(t, with...)
	admin, collab, sup := firm.Admin(), firm.Staff(), firm.Supervised()
	contact := firm.Contact(func(c *models.Contact) { c.Name = "Pessoa de teste" })
	opp := firm.Opportunity(contact)

	return proposalEnv{firm: firm, admin: admin, collaborator: collab, supervised: sup, opp: opp}
}

func proposalBase(oppID int64) string {
	return fmt.Sprintf("/erp/crm/oportunidades/%d/propostas", oppID)
}

func validProposalTerms() map[string]any {
	return map[string]any{
		"fee":                    map[string]any{"mode": "fixo", "fixed_cents": 100000},
		"object":                 "Elaboração de parecer",
		"scope":                  "specific",
		"instance":               "Primeira instância",
		"payment":                "Pagamento em duas parcelas",
		"expenses_included":      false,
		"court_costs_included":   false,
		"settlement":             "Honorários preservados em caso de acordo.",
		"sucumbencia":            "Pertence ao advogado, salvo acordo em contrário.",
		"adjustment_termination": "Verificar o trabalho realizado na rescisão.",
		"validity_days":          30,
		"service_uf":             "SP",
	}
}

func cloneTerms(overrides map[string]any) map[string]any {
	out := validProposalTerms()
	maps.Copy(out, overrides)

	return out
}

func createDraftProposal(t *testing.T, admin *tests.Member, opp models.Opportunity) models.Proposal {
	t.Helper()
	admin.Client().WithoutRedirects().PostJSON(proposalBase(opp.ID), map[string]any{}).AssertRedirectContains(proposalBase(opp.ID) + "/")
	row, err := model.Query[models.Proposal]().WhereEq("firm_id", opp.FirmID).
		WhereEq("opportunity_id", opp.ID).OrderByDesc("id").First(admin.Firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return row
}

func parseUTC(t *testing.T, raw string) time.Time {
	t.Helper()
	ts, err := time.Parse(time.RFC3339, raw)
	if err != nil {
		t.Fatal(err)
	}

	return ts
}

func proposalFindings(t *testing.T, view *webtest.Response) []fees.Finding {
	t.Helper()

	return view.Prop[[]fees.Finding]("review.assessment.findings")
}

func hasFinding(findings []fees.Finding, code string, sev fees.Severity) bool {
	for _, f := range findings {
		if f.Code == code && f.Severity == sev {
			return true
		}
	}

	return false
}

func assertFindingsContainCodes(t *testing.T, findings []fees.Finding, sev fees.Severity, codes []string) {
	t.Helper()
	for _, code := range codes {
		if !hasFinding(findings, code, sev) {
			t.Fatalf("missing finding %s (%s) in %+v", code, sev, findings)
		}
	}
}

func sendProposal(actor *tests.Member, href, digest string, confirmations []string) *webtest.Response {
	return actor.Client().WithoutRedirects().PostJSON(href+"/enviar", map[string]any{
		"digest": digest, "confirmations": confirmations,
	})
}

func mustExecProposal(t *testing.T, firm *tests.Firm, query string, args ...any) {
	t.Helper()
	if _, err := db.Exec(firm.Client.Context(), query, args...); err != nil {
		t.Fatal(err)
	}
}
