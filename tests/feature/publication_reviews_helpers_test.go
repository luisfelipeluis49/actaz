package feature_test

import (
	"fmt"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/tests"
)

// reviewWorld is a firm whose imported publication produced a deadline, so a
// later change of the publication flags it (#91).
type reviewWorld struct {
	a, b     *tests.Firm
	admin    *tests.Member
	kase     models.LegalCase
	pub      models.Publication
	deadline models.Deadline
}

func newReviewWorld(t *testing.T) reviewWorld {
	t.Helper()

	a, b := tests.TwoFirms(t)
	number := pubCaseNumber
	admin := a.Admin()
	admin.OAB("999001", "SP")
	w := reviewWorld{a: a, b: b, admin: admin, kase: a.Case(func(c *models.LegalCase) { c.CaseNumber = &number; c.Title = "Ação de Cobrança A" })}
	w.importItems(t, originalItem(t))
	w.pub = *storedPub(t, a, "900000001")
	body := map[string]any{
		"title": "Contestação", "kind": "procedural", "length": 15, "unit": "business_days", "assignee_id": admin.User.ID, "soft_offset_days": 2,
	}
	wantSaved(t, admin.Client().WithoutRedirects().PostJSON(pubPath(w.pub)+"/prazos", body))
	w.deadline = w.reloadDeadline(t)

	return w
}

func (w reviewWorld) reloadDeadline(t *testing.T) models.Deadline {
	t.Helper()

	links, err := model.Query[models.PublicationDeadline]().WhereEq("publication_id", w.pub.ID).Get(w.a.Client.Context())
	if err != nil || len(links) != 1 {
		t.Fatalf("links = %d, %v", len(links), err)
	}
	d, err := model.Query[models.Deadline]().WhereEq("id", links[0].DeadlineID).First(w.a.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return d
}

func (w reviewWorld) deadlineNow(t *testing.T) models.Deadline {
	t.Helper()

	d, err := model.Query[models.Deadline]().WhereEq("id", w.deadline.ID).First(w.a.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return d
}

func originalItem(t *testing.T) map[string]any {
	t.Helper()

	return djenFixture(t, "comunicacao.json")[0]
}

func cancelledItem(t *testing.T) map[string]any { return cancelledFixture(t) }

// changedItem is the same communication with corrected text and a new
// availability date.
func changedItem(t *testing.T) map[string]any {
	t.Helper()

	item := originalItem(t)
	item["texto"] = "<p>Intimação retificada: prazo de 15 dias.</p>"
	item["data_disponibilizacao"], item["datadisponibilizacao"] = "2026-12-02", "02/12/2026"

	return item
}

func (w reviewWorld) importItems(t *testing.T, items ...map[string]any) {
	t.Helper()

	from, caseFrom := date.Date{Year: 2026, Month: 11, Day: 26}, date.Date{Year: 2026, Month: 11, Day: 23}
	plan := publications.Plan{From: from, To: date.Date{Year: 2026, Month: 12, Day: 2}, CaseFrom: &caseFrom}
	if _, err := publications.ImportForFirm(w.a.Client.Context(), publications.NewFake(items), w.a.Model.ID, plan); err != nil {
		t.Fatalf("importing: %v", err)
	}
}

// reviewsOf are the reviews of the deadline, oldest first.
func (w reviewWorld) reviewsOf(t *testing.T) []models.PublicationReview {
	t.Helper()

	rows, err := model.Query[models.PublicationReview]().WhereEq("deadline_id", w.deadline.ID).OrderBy("id").Get(w.a.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

// pending is the deadline's only review.
func (w reviewWorld) pending(t *testing.T) models.PublicationReview {
	t.Helper()

	all := w.reviewsOf(t)
	if len(all) != 1 {
		t.Fatalf("%d reviews, want exactly one", len(all))
	}

	return all[0]
}

func (w reviewWorld) reviewNow(t *testing.T, id int64) models.PublicationReview {
	t.Helper()

	rv, err := model.Query[models.PublicationReview]().WhereEq("id", id).First(w.a.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return rv
}

func reviewPath(rv models.PublicationReview) string {
	return fmt.Sprintf("/erp/juridico/prazos/revisoes-publicacao/%d", rv.ID)
}

// previewedFatal is the fatal date the preview shows for the trigger date, as
// the page does before saving.
func (w reviewWorld) previewedFatal(t *testing.T, rv models.PublicationReview, trigger string) string {
	t.Helper()

	res := tests.JSON(w.admin.Client()).Get(reviewPath(rv) + "/calculo?trigger_date=" + trigger)
	res.AssertOK()
	calc := res.JSON[map[string]any]()["calculation"].(map[string]any)

	return calc["fatal_date"].(string)
}

func (w reviewWorld) decide(rv models.PublicationReview, body map[string]any) *webtest.Response {
	return tests.JSON(w.admin.Client().WithoutRedirects()).PostJSON(reviewPath(rv)+"/decisao", body)
}

// closeDeadline completes the deadline, as if done meanwhile.
func (w reviewWorld) closeDeadline(t *testing.T) {
	t.Helper()

	d := w.deadlineNow(t)
	if err := model.Update(w.a.Client.Context(), &d, db.Values{"completed_at": time.Now().UTC()}); err != nil {
		t.Fatal(err)
	}
}
