package feature_test

import (
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestOtherFirmsPublicationsAreNotFound(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	w := newPubWorld(t, home)
	theirs := other.Publication(func(p *models.Publication) { p.Status = models.PublicationMatched })
	client, path := tests.JSON(w.admin.Client()), pubPath(theirs)
	client.Get(path).AssertNotFound()
	client.PostJSON(path+"/processo", map[string]any{"legal_case_id": w.kase.ID}).AssertNotFound()
	client.PostJSON(path+"/descarte", map[string]any{"reason": "teste"}).AssertNotFound()
	client.DeleteJSON(path + "/descarte").AssertNotFound()
	client.PostJSON(path+"/prazos", pubDeadlineBody()).AssertNotFound()
	if got := reloadedPublication(t, other, theirs.ID); got.Status != models.PublicationMatched || got.SeenAt != nil {
		t.Fatalf("another firm's publication changed: %+v", got)
	}
}

func TestLinkingToACaseMarksItMatchedByHand(t *testing.T) {
	t.Parallel()

	w := newPubWorld(t, tests.NewFirm(t))
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(pubPath(w.unmatched)+"/processo", map[string]any{"legal_case_id": w.kase.ID}))

	got := reloadedPublication(t, w.firm, w.unmatched.ID)
	if *got.LegalCaseID != w.kase.ID || got.Status != models.PublicationMatched || *got.MatchReason != models.MatchManual || *got.MatchedByUserID != w.admin.User.ID {
		t.Fatalf("linked %+v", got)
	}
	if courtLogs(t, w.firm, "Publication", got.ID)["publication.linked"]["legal_case_id"] != float64(w.kase.ID) {
		t.Fatal("the link was not logged")
	}
}

func TestAnotherFirmsCaseCannotBeLinked(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	w, foreign := newPubWorld(t, home), other.Case()
	tests.JSON(w.admin.Client()).PostJSON(pubPath(w.unmatched)+"/processo", map[string]any{"legal_case_id": foreign.ID}).
		AssertInvalidMessage("legal_case_id", "Selecione um processo do escritório.")
	if reloadedPublication(t, w.firm, w.unmatched.ID).LegalCaseID != nil {
		t.Fatal("the publication was linked to another firm's case")
	}
}

func TestDismissingNeedsAReasonAndCanBeUndone(t *testing.T) {
	t.Parallel()

	w := newPubWorld(t, tests.NewFirm(t))
	path := pubPath(w.unmatched) + "/descarte"
	tests.JSON(w.admin.Client()).PostJSON(path, map[string]any{"reason": ""}).AssertInvalidMessage("reason", "Informe o motivo do descarte.")
	client := w.admin.Client().WithoutRedirects()
	wantSaved(t, client.PostJSON(path, map[string]any{"reason": "Processo de outro escritório"}))
	got := reloadedPublication(t, w.firm, w.unmatched.ID)
	if got.Status != models.PublicationDismissed || *got.DismissedReason != "Processo de outro escritório" {
		t.Fatalf("dismissed %+v", got)
	}
	wantSaved(t, client.DeleteJSON(path))
	if got := reloadedPublication(t, w.firm, w.unmatched.ID); got.Status != models.PublicationUnmatched || got.DismissedReason != nil {
		t.Fatalf("restored %+v", got)
	}
	wantActions(t, actionsFor(t, w.firm, "Publication", w.unmatched.ID), "publication.dismissed", "publication.restored")
}

func TestADeadlineFromAPublicationRunsTheEngineFromTheAvailabilityDate(t *testing.T) {
	t.Parallel()

	w := newPubWorld(t, tests.NewFirm(t))
	// No CNJ number, so no court: the dates rely on the national calendar only.
	plain := w.firm.Case()
	pub := w.firm.Publication(func(p *models.Publication) {
		manual := models.MatchManual
		p.AvailabilityDate, p.LegalCaseID, p.MatchReason, p.Status = agendaDay(t, "2026-09-04"), &plain.ID, &manual, models.PublicationMatched
	})
	body := override(pubDeadlineBody(), map[string]any{"assignee_id": w.admin.User.ID})
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(pubPath(pub)+"/prazos", body))

	wantPublicationDeadline(t, w, pub, plain)
	got := w.admin.Client().Get(pubPath(pub)).Prop[[]map[string]any]("deadlines")
	if len(got) != 1 {
		t.Fatalf("the detail lists %d deadlines", len(got))
	}
}

// wantPublicationDeadline: availability Fri 04/09/2026, Mon 07/09 holiday → publication Tue 08/09 → 15 business days
// → Tue 29/09/2026 (Art. 219, Art. 224 §§2º-3º CPC); the internal target is Fri 25/09/2026.
func wantPublicationDeadline(t testing.TB, w pubWorld, pub models.Publication, kase models.LegalCase) {
	t.Helper()

	rows, err := model.Query[models.Deadline]().WhereEq("legal_case_id", kase.ID).Get(w.firm.Client.Context())
	if err != nil || len(rows) != 1 {
		t.Fatalf("%d deadlines, err %v", len(rows), err)
	}
	d := rows[0]
	wantDate(t, "fatal", d.FatalDeadline, "2026-09-29")
	wantDate(t, "soft", d.SoftDeadline, "2026-09-25")
	wantDate(t, "publication", *d.PublicationDate, "2026-09-08")
	if *d.TriggerKind != deadlines.Availability || d.CourtRef != nil || d.Title != "Manifestação" {
		t.Fatalf("stored %+v", d)
	}
	wantProcessed(t, w, pub, d.ID)
}

func wantProcessed(t testing.TB, w pubWorld, pub models.Publication, deadlineID int64) {
	t.Helper()

	links, err := model.Query[models.PublicationDeadline]().WhereEq("publication_id", pub.ID).Get(w.firm.Client.Context())
	if err != nil || len(links) != 1 || links[0].DeadlineID != deadlineID || *links[0].CreatedByID != w.admin.User.ID {
		t.Fatalf("links %v, err %v", links, err)
	}
	if reloadedPublication(t, w.firm, pub.ID).Status != models.PublicationProcessed {
		t.Fatal("the publication was not marked processed")
	}
}

func TestPublicationDeadlinesNeedALinkedActivePublication(t *testing.T) {
	t.Parallel()

	w := newPubWorld(t, tests.NewFirm(t))
	client := tests.JSON(w.admin.Client())
	client.PostJSON(pubPath(w.unmatched)+"/prazos", pubDeadlineBody()).AssertInvalidMessage("legal_case_id", "Vincule a publicação a um processo antes de gerar o prazo.")
	cancelled := w.firm.Publication(func(p *models.Publication) {
		day := agendaDay(t, "2026-12-02")
		p.LegalCaseID, p.Status, p.CancelledOn = &w.kase.ID, models.PublicationMatched, &day
	})
	client.PostJSON(pubPath(cancelled)+"/prazos", pubDeadlineBody()).
		AssertInvalidMessage("title", "A publicação foi cancelada na fonte; não é possível gerar prazo a partir dela.")
	res := client.PostJSON(pubPath(w.matched)+"/prazos", map[string]any{"title": "", "kind": "procedural", "unit": "business_days"})
	res.AssertInvalidMessage("title", "Informe o título do prazo.")
	res.AssertInvalidMessage("length", "Informe a duração do prazo.")
	if n := deadlineCount(t, calendarWorld{firm: w.firm}, w.kase.ID); n != 0 {
		t.Fatalf("%d deadlines stored", n)
	}
}

func TestPublicationViewersCannotTriage(t *testing.T) {
	t.Parallel()

	w := newPubWorld(t, tests.NewFirm(t))
	staff := tests.JSON(w.staff.Client())
	tests.AssertForbidden(t, staff.PostJSON(pubPath(w.unmatched)+"/descarte", map[string]any{"reason": "teste"}))
	tests.AssertForbidden(t, staff.PostJSON(pubPath(w.unmatched)+"/processo", map[string]any{"legal_case_id": w.kase.ID}))
	tests.AssertForbidden(t, staff.PostJSON(pubPath(w.matched)+"/prazos", pubDeadlineBody()))
}

func TestTheInboxWorksForAFirmWithoutCases(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	oab := models.MatchOAB
	pub := firm.Publication(func(p *models.Publication) { p.MatchReason = &oab })
	admin := firm.Admin().Client()
	rows := admin.Get(publicationsPath).Prop[[]map[string]any]("publications.data")
	if len(rows) != 1 || rows[0]["id"] != float64(pub.ID) {
		t.Fatalf("rows = %v", rows)
	}
	admin.Get(pubPath(pub)).AssertOK()
}
