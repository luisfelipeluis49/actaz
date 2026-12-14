package feature_test

import (
	"os"
	"path/filepath"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/tests"
)

// importWorld is the anonymised DJEN fixture's firm: a case with the fixture's
// CNJ number and a lawyer holding its OAB pair, plus a second firm without both.
type importWorld struct {
	a, b   *tests.Firm
	admin  *tests.Member
	kase   models.LegalCase
	source *publications.Fake
}

func newImportWorld(t *testing.T) importWorld {
	t.Helper()

	a, b := tests.TwoFirms(t)
	number := pubCaseNumber
	admin := a.Admin()
	admin.OAB("999001", "SP")

	return importWorld{
		a: a, b: b, admin: admin, source: publications.NewFake(djenFixture(t, "comunicacao.json")),
		kase: a.Case(func(c *models.LegalCase) { c.CaseNumber = &number; c.Title = "Ação de Cobrança A" }),
	}
}

func djenFixture(t *testing.T, name string) []map[string]any {
	t.Helper()

	body, err := os.ReadFile(filepath.Join("..", "fixtures", "djen", name))
	if err != nil {
		t.Fatal(err)
	}
	items, err := publications.DecodeItems(body)
	if err != nil {
		t.Fatal(err)
	}

	return items
}

// cancelledFixture is the cancelled version of the first fixture item.
func cancelledFixture(t *testing.T) map[string]any {
	t.Helper()

	body, err := os.ReadFile(filepath.Join("..", "fixtures", "djen", "cancelled_item.json"))
	if err != nil {
		t.Fatal(err)
	}
	items, err := publications.DecodeItems([]byte(`{"items":[` + string(body) + `]}`))
	if err != nil {
		t.Fatal(err)
	}

	return items[0]
}

func importPlan(withCases bool) publications.Plan {
	plan := publications.Plan{From: date.Date{Year: 2026, Month: 11, Day: 26}, To: date.Date{Year: 2026, Month: 12, Day: 1}}
	if withCases {
		from := date.Date{Year: 2026, Month: 11, Day: 23}
		plan.CaseFrom = &from
	}

	return plan
}

func (w importWorld) run(t *testing.T, firm *tests.Firm, withCases bool) publications.Summary {
	t.Helper()

	summary, err := publications.ImportForFirm(firm.Client.Context(), w.source, firm.Model.ID, importPlan(withCases))
	if err != nil {
		t.Fatalf("importing: %v", err)
	}

	return summary
}

// storedPub is the firm's publication with the source id, or nil.
func storedPub(t *testing.T, firm *tests.Firm, sourceID string) *models.Publication {
	t.Helper()

	rows, err := model.Query[models.Publication]().WhereEq("firm_id", firm.Model.ID).WhereEq("source_id", sourceID).Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	if len(rows) == 0 {
		return nil
	}

	return &rows[0]
}

func revisionCount(t *testing.T, firm *tests.Firm) int {
	t.Helper()

	n, err := model.Query[models.PublicationRevision]().Count(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return n
}
