package feature_test

import (
	"fmt"
	"slices"
	"testing"
	"time"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	publicationsPath = "/erp/juridico/publicacoes"
	pubCaseNumber    = "1000123-35.2024.8.26.0100"
)

// pubWorld is a firm with a numbered case, a matched and an unmatched publication.
type pubWorld struct {
	firm               *tests.Firm
	admin, staff       *tests.Member
	kase               models.LegalCase
	matched, unmatched models.Publication
}

func newPubWorld(t *testing.T, firm *tests.Firm) pubWorld {
	t.Helper()

	number, other := pubCaseNumber, "0001234-32.2023.5.02.0001"
	kase := firm.Case(func(c *models.LegalCase) { c.CaseNumber = &number; c.Title = "Ação de Cobrança A" })
	text, matchedBy, oab := "<p>Intima&ccedil;&atilde;o sint&eacute;tica A.</p>", models.MatchCNJNumber, models.MatchOAB

	return pubWorld{
		firm: firm, admin: firm.Admin(), staff: firm.Staff(), kase: kase,
		matched: firm.Publication(func(p *models.Publication) {
			p.CaseNumber, p.AvailabilityDate, p.RawText, p.LegalCaseID = &number, agendaDay(t, "2026-09-04"), text, &kase.ID
			p.MatchReason, p.Status = &matchedBy, models.PublicationMatched
		}),
		unmatched: firm.Publication(func(p *models.Publication) { p.CaseNumber, p.MatchReason = &other, &oab }),
	}
}

func pubPath(p models.Publication) string { return fmt.Sprintf("%s/%d", publicationsPath, p.ID) }

func pubDeadlineBody() map[string]any {
	return map[string]any{"title": "Manifestação", "kind": "procedural", "length": 15, "unit": "business_days", "soft_offset_days": 2}
}

func reloadedPublication(t testing.TB, firm *tests.Firm, id int64) models.Publication {
	t.Helper()

	row, err := model.Query[models.Publication]().WhereEq("id", id).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return row
}

func rowIDs(rows []map[string]any) []int64 {
	ids := make([]int64, 0, len(rows))
	for _, row := range rows {
		ids = append(ids, int64(row["id"].(float64)))
	}
	slices.Sort(ids)

	return ids
}

func TestPublicationsGuestsAreRedirectedToLogin(t *testing.T) {
	t.Parallel()

	guest := tests.NewFirm(t).Guest()
	tests.AssertUnauthenticated(t, guest.Get(publicationsPath))
	tests.AssertUnauthenticated(t, guest.Post(publicationsPath+"/1/descarte", nil))
}

func TestTheInboxListsOnlyTheFirmsPublications(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	w := newPubWorld(t, home)
	theirs := other.Publication()
	res := tests.AssertInertia(t, w.admin.Client().Get(publicationsPath), "Erp/Law/Publications/Index", nil)
	rows := res.Prop[[]map[string]any]("publications.data")
	if len(rows) != 2 {
		t.Fatalf("%d rows, want the firm's 2", len(rows))
	}
	tests.AssertNoLeak(t, res, "raw_text", "raw_payload")
	got := other.Admin().Client().Get(publicationsPath + "?status=all").Prop[[]map[string]any]("publications.data")
	if len(got) != 1 || got[0]["id"] != float64(theirs.ID) {
		t.Fatalf("other firm sees %v", got)
	}
}

func TestEachInboxFilterSelectsItsOwnSet(t *testing.T) {
	t.Parallel()

	w := newPubWorld(t, tests.NewFirm(t))
	seen := w.firm.Publication(func(p *models.Publication) { now := time.Now(); p.SeenAt = &now })
	reason := "Sem relação com o escritório"
	dismissed := w.firm.Publication(func(p *models.Publication) { p.Status, p.DismissedReason = models.PublicationDismissed, &reason })
	processed := w.firm.Publication(func(p *models.Publication) { p.Status, p.LegalCaseID = models.PublicationProcessed, &w.kase.ID })

	for filter, ids := range w.filterSets(seen, dismissed, processed) {
		slices.Sort(ids)
		got := rowIDs(w.admin.Client().Get(publicationsPath + "?status=" + filter).Prop[[]map[string]any]("publications.data"))
		if !slices.Equal(got, ids) {
			t.Fatalf("filter %s lists %v, want %v", filter, got, ids)
		}
	}
}

// filterSets are the publications each inbox filter must list.
func (w pubWorld) filterSets(seen, dismissed, processed models.Publication) map[string][]int64 {
	return map[string][]int64{
		"pending": {w.matched.ID, w.unmatched.ID, seen.ID}, "new": {w.matched.ID, w.unmatched.ID}, "matched": {w.matched.ID},
		"unmatched": {w.unmatched.ID, seen.ID}, "dismissed": {dismissed.ID}, "processed": {processed.ID},
		"all": {w.matched.ID, w.unmatched.ID, seen.ID, dismissed.ID, processed.ID},
	}
}

func TestThePublicationDetailShowsPlainTextAndMarksItSeen(t *testing.T) {
	t.Parallel()

	w := newPubWorld(t, tests.NewFirm(t))
	res := tests.AssertInertia(t, w.staff.Client().Get(pubPath(w.matched)), "Erp/Law/Publications/Show", map[string]any{
		"publication.text": "Intimação sintética A.", "publication.court_ref": "8.26", "linked_case.id": float64(w.kase.ID), "can_manage": false,
	})
	tests.AssertNoLeak(t, res, "raw_text", "raw_payload")
	if reloadedPublication(t, w.firm, w.matched.ID).SeenAt == nil {
		t.Fatal("the publication was not marked seen")
	}
}
