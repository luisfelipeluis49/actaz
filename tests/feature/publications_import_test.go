package feature_test

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

func TestImportMatchesByCNJNumberFirstThenByOABPair(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)

	if got := w.run(t, w.a, true).ItemsNew; got != 2 {
		t.Fatalf("new = %d, want 2", got)
	}

	wantMatchedByCNJ(t, w, storedPub(t, w.a, "900000001"))
	unmatched := storedPub(t, w.a, "900000002")
	if unmatched.LegalCaseID != nil || *unmatched.MatchReason != "oab" || unmatched.Status != "unmatched" || *unmatched.SuggestedUserID != w.admin.User.ID {
		t.Fatalf("matched by OAB = %+v", unmatched)
	}
}

func wantMatchedByCNJ(t *testing.T, w importWorld, matched *models.Publication) {
	t.Helper()

	if matched.LegalCaseID == nil || *matched.LegalCaseID != w.kase.ID || *matched.MatchReason != "cnj_number" || matched.Status != "matched" {
		t.Fatalf("matched by CNJ = %+v", matched)
	}
	if *matched.CaseNumber != pubCaseNumber || *matched.SuggestedUserID != w.admin.User.ID || !strings.Contains(matched.RawText, "Intima") {
		t.Errorf("content/suggestion wrong: %+v", matched)
	}
	if id, _ := matched.RawPayload.V["id"].(float64); id != 900000001 {
		t.Errorf("payload id = %v", matched.RawPayload.V["id"])
	}
}

func TestPublicationDateIsTheFirstBusinessDayAfterAvailability(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)

	w.run(t, w.a, false)

	// CPC Art. 224 §2º / Lei 11.419/2006 Art. 4º §3º: available Tue 01/12/2026 → published Wed 02/12/2026.
	row := storedPub(t, w.a, "900000001")
	if row.AvailabilityDate != (date.Date{Year: 2026, Month: 12, Day: 1}) || row.PublicationDate == nil || *row.PublicationDate != (date.Date{Year: 2026, Month: 12, Day: 2}) {
		t.Fatalf("availability %s, publication %v", row.AvailabilityDate, row.PublicationDate)
	}
	if row.PublicationRuleVersion == nil || *row.PublicationRuleVersion == "" {
		t.Error("the rule version must be stored")
	}
}

func TestItemsMatchingNothingLeaveNoTrace(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)

	w.run(t, w.a, true)

	// Item 900000003 names only a third party's lawyer and an unknown case (LGPD Art. 6º III).
	if storedPub(t, w.a, "900000003") != nil {
		t.Fatal("an item matching nothing must not be stored")
	}
	if n := revisionCount(t, w.a); n != 0 {
		t.Errorf("revisions = %d", n)
	}
	wantRedactedRuns(t, w)
	wantCleanImportLog(t, w)
}

func wantRedactedRuns(t *testing.T, w importWorld) {
	t.Helper()

	runs, err := model.Query[models.PublicationImportRun]().WhereEq("firm_id", w.a.Model.ID).Get(w.a.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	for _, run := range runs {
		if strings.Contains(run.QueryKey, "999001") || strings.Contains(run.QueryKey, "1000123") {
			t.Errorf("query key %q is not redacted", run.QueryKey)
		}
	}
}

func wantCleanImportLog(t *testing.T, w importWorld) {
	t.Helper()

	logs, err := model.Query[models.ActivityLog]().WhereEq("firm_id", w.a.Model.ID).WhereEq("action", "publication.imported").Get(w.a.Client.Context())
	if err != nil || len(logs) != 2 {
		t.Fatalf("import logs = %d, %v", len(logs), err)
	}
	for _, log := range logs {
		if text := fmt.Sprint(log.Metadata.V); strings.Contains(text, "Intima") || strings.Contains(text, "EXEMPLO") {
			t.Errorf("activity metadata leaks publication content: %s", text)
		}
	}
}

// touchedFixture changes only a bookkeeping field of the first item.
func touchedFixture(t *testing.T) []map[string]any {
	t.Helper()

	items := djenFixture(t, "comunicacao.json")
	items[0]["destinatarioadvogados"].([]any)[0].(map[string]any)["updated_at"] = "2026-12-02T08:00:00"

	return items
}

func TestReImportsAreIdempotent(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)
	w.run(t, w.a, true)
	first := storedPub(t, w.a, "900000001")

	w.source.SetItems(touchedFixture(t))
	summary := w.run(t, w.a, true)

	if summary.ItemsNew != 0 || summary.ItemsChanged != 0 {
		t.Fatalf("summary = %+v", summary)
	}
	again := storedPub(t, w.a, "900000001")
	if again.ID != first.ID || again.LastSeenAt.Before(first.LastSeenAt) {
		t.Errorf("same row expected, got %d/%d", again.ID, first.ID)
	}
	if n := revisionCount(t, w.a); n != 0 {
		t.Errorf("revisions = %d", n)
	}
}

func TestACancellationIsDetectedAndThePreviousTextKeptAsARevision(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)
	w.run(t, w.a, false)
	before := storedPub(t, w.a, "900000001")

	// DJEN spec (DELETE): once available, "o conteúdo será substituído pelo motivo de cancelamento".
	items := djenFixture(t, "comunicacao.json")
	items[0] = cancelledFixture(t)
	w.source.SetItems(items)
	summary := w.run(t, w.a, false)

	if summary.ItemsChanged != 1 || summary.ItemsGone != 1 {
		t.Fatalf("summary = %+v", summary)
	}
	after := storedPub(t, w.a, "900000001")
	wantCancelled(t, w, before, after)
	wantRevisionOf(t, w, before, after)
}

func wantCancelled(t *testing.T, w importWorld, before, after *models.Publication) {
	t.Helper()

	if after.ID != before.ID || after.SourceActive || after.CancelledOn == nil || *after.CancelledOn != (date.Date{Year: 2026, Month: 12, Day: 2}) {
		t.Fatalf("cancellation not recorded: %+v", after)
	}
	if after.CancellationReason == nil || *after.CancellationReason != "Publicado por engano" || *after.LegalCaseID != w.kase.ID {
		t.Errorf("reason/link wrong: %+v", after)
	}
}

func wantRevisionOf(t *testing.T, w importWorld, before, after *models.Publication) {
	t.Helper()

	revisions, err := model.Query[models.PublicationRevision]().WhereEq("publication_id", after.ID).Get(w.a.Client.Context())
	if err != nil || len(revisions) != 1 {
		t.Fatalf("revisions = %d, %v", len(revisions), err)
	}
	if revisions[0].ContentSHA256 != before.ContentSHA256 || revisions[0].RawPayload.V["texto"] != before.RawPayload.V["texto"] {
		t.Errorf("the previous content must be kept: %+v", revisions[0])
	}
	if got := actionsFor(t, w.a, "Publication", after.ID); !slices.Contains(got, "publication.cancelled") {
		t.Errorf("actions = %v", got)
	}
}

func TestEachFirmKeepsItsOwnCopy(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)
	number := pubCaseNumber
	caseB := w.b.Case(func(c *models.LegalCase) { c.CaseNumber = &number; c.Title = "Processo B" })

	w.run(t, w.a, true)
	w.run(t, w.b, true)

	copyA, copyB := storedPub(t, w.a, "900000001"), storedPub(t, w.b, "900000001")
	if copyA.ID == copyB.ID || *copyA.LegalCaseID != w.kase.ID || *copyB.LegalCaseID != caseB.ID {
		t.Fatalf("copies = %+v / %+v", copyA, copyB)
	}
	// Firm B has no OAB registration, so the OAB-only item is not kept for it.
	if storedPub(t, w.b, "900000002") != nil {
		t.Error("the OAB-only item leaked to the other firm")
	}
}

func TestAnUnmatchedPublicationIsLinkedOnceItsCaseIsRegistered(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)
	w.run(t, w.a, false)

	number := "0001234-32.2023.5.02.0001"
	late := w.a.Case(func(c *models.LegalCase) { c.CaseNumber = &number; c.Title = "Reclamação trabalhista" })
	w.run(t, w.a, false)

	linked := storedPub(t, w.a, "900000002")
	if linked.LegalCaseID == nil || *linked.LegalCaseID != late.ID || linked.Status != "matched" || *linked.MatchReason != "cnj_number" {
		t.Fatalf("late link = %+v", linked)
	}
}

func TestQueriesUseActiveMembersPairsAndCaseNumbersOnlyWhenPlanned(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)
	former := w.a.Lawyer()
	former.OAB("999555", "MG")
	if err := model.Update(w.a.Client.Context(), &former.Membership, map[string]any{"active": false}); err != nil {
		t.Fatal(err)
	}

	w.run(t, w.a, false)
	wantQueries(t, w.source.Queries(), []publications.Query{{Number: "999001", State: "SP", From: importPlan(false).From, To: importPlan(false).To}})

	w.run(t, w.a, true)
	wantCaseQuery(t, w.source.Queries(), "10001233520248260100")
}

func wantQueries(t *testing.T, got, want []publications.Query) {
	t.Helper()

	if len(got) != len(want) || got[0] != want[0] {
		t.Fatalf("queries = %+v, want %+v", got, want)
	}
}

func wantCaseQuery(t *testing.T, got []publications.Query, digits string) {
	t.Helper()

	for _, q := range got {
		if q.Digits == digits && q.From == (date.Date{Year: 2026, Month: 11, Day: 23}) {
			return
		}
	}
	t.Fatalf("no case query for %s in %+v", digits, got)
}

func TestEveryQueryWritesAnAuditRowEvenWhenItFails(t *testing.T) {
	t.Parallel()
	w := newImportWorld(t)

	w.run(t, w.a, false)
	w.source.Fail()
	if got := w.run(t, w.a, false).FailedQueries; got != 1 {
		t.Fatalf("failed queries = %d", got)
	}

	runs, err := model.Query[models.PublicationImportRun]().WhereEq("firm_id", w.a.Model.ID).OrderBy("id").Get(w.a.Client.Context())
	if err != nil || len(runs) != 2 {
		t.Fatalf("runs = %d, %v", len(runs), err)
	}
	wantOKRun(t, runs[0])
	wantFailedRun(t, runs[1])
}

func wantOKRun(t *testing.T, run models.PublicationImportRun) {
	t.Helper()

	if run.Source != "fake" || run.QueryKind != "oab" || run.QueryKey != "SP/…01" || *run.HTTPStatus != 200 {
		t.Errorf("ok run = %+v", run)
	}
	if run.ItemsSeen != 2 || run.ItemsKept != 2 || run.ItemsNew != 2 || run.Error != nil || run.FinishedAt == nil {
		t.Errorf("ok run counts = %+v", run)
	}
}

func wantFailedRun(t *testing.T, run models.PublicationImportRun) {
	t.Helper()

	if *run.HTTPStatus != 503 || run.ItemsSeen != 0 || run.Error == nil {
		t.Fatalf("failed run = %+v", run)
	}
	if !strings.Contains(*run.Error, "HTTP 503") || strings.Contains(*run.Error, "999001") {
		t.Errorf("error = %q", *run.Error)
	}
}
