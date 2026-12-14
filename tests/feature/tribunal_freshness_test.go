package feature_test

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/httpclienttest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/tests"
)

func tribunalFixture(t *testing.T) json.RawMessage {
	t.Helper()

	body, err := os.ReadFile(filepath.Join("..", "fixtures", "djen", "tribunal.json"))
	if err != nil {
		t.Fatal(err)
	}

	return body
}

func storeTribunalFixture(t *testing.T, firm *tests.Firm) {
	t.Helper()

	statuses, err := publications.ParseStatuses(tribunalFixture(t))
	if err != nil {
		t.Fatal(err)
	}
	if _, err := publications.StoreStatuses(firm.Client.Context(), statuses, time.Now().UTC()); err != nil {
		t.Fatal(err)
	}
}

func activeCaseWithCNJ(firm *tests.Firm, number string) models.LegalCase {
	return firm.Case(func(c *models.LegalCase) {
		c.Title, c.CaseNumber, c.Status = "Processo "+number, &number, "active"
	})
}

func TestFetchesTheTribunalListThroughTheLimiter(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond("comunicaapi.pje.jus.br/api/v1/comunicacao/tribunal", httpclienttest.JSON(tribunalFixture(t)))
	limiter := publications.NewRateLimiter(&sleepClock{})

	statuses, err := publications.FetchStatuses(w.firm.Client.Context(), publications.DJENBaseURL, limiter)
	if err != nil || len(statuses) != 6 {
		t.Fatalf("statuses = %d, %v", len(statuses), err)
	}
	trf3 := findStatus(statuses, "TRF3")
	if trf3 == nil || trf3.LastSentOn == nil || *trf3.LastSentOn != (date.Date{Year: 2026, Month: time.December, Day: 2}) {
		t.Fatalf("TRF3 = %+v", trf3)
	}
	w.http.AssertSent(func(r *httpclienttest.Request) bool { return strings.HasSuffix(r.URL, "/api/v1/comunicacao/tribunal") })
}

func findStatus(statuses []publications.TribunalStatus, acronym string) *publications.TribunalStatus {
	for i := range statuses {
		if statuses[i].Acronym == acronym {
			return &statuses[i]
		}
	}

	return nil
}

func TestAFailedCheckReportsNoURLOrBody(t *testing.T) {
	t.Parallel()
	w := newDJENWorld(t)
	w.http.Respond("comunicaapi.pje.jus.br/*", httpclienttest.Status(503))

	_, err := publications.FetchStatuses(w.firm.Client.Context(), publications.DJENBaseURL, publications.NewRateLimiter(&sleepClock{}))
	se, ok := err.(*publications.SourceError)
	if !ok || se.HTTPStatus == nil || *se.HTTPStatus != 503 || strings.Contains(se.Error(), "http") {
		t.Fatalf("err = %v", err)
	}
}

func TestStoringIsAnUpsertIntoTheGlobalTable(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	storeTribunalFixture(t, firm)
	storeTribunalFixture(t, firm)

	n, err := model.Query[models.DjenTribunal]().Count(firm.Client.Context())
	if err != nil || n != 6 {
		t.Fatalf("count = %d, %v", n, err)
	}
	tjsp, err := model.Query[models.DjenTribunal]().WhereEq("acronym", "TJSP").First(firm.Client.Context())
	if err != nil || tjsp.State == nil || *tjsp.State != "SP" || tjsp.LastSentOn == nil ||
		*tjsp.LastSentOn != (date.Date{Year: 2026, Month: time.December, Day: 3}) {
		t.Fatalf("tjsp = %+v, %v", tjsp, err)
	}
}

func TestTheScheduledCheckDoesNothingWhileTheFlagsAreOff(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	httpFake := httpclienttest.New(firm.Client).PreventStrayRequests()

	firm.Client.Attempt(jobs.CheckTribunalFreshness{}).AssertSucceeded()

	httpFake.AssertNothingSent()
	if n, err := model.Query[models.DjenTribunal]().Count(firm.Client.Context()); err != nil || n != 0 {
		t.Fatalf("count = %d, %v", n, err)
	}
}

func TestCountsBusinessDaysWithTheCourtCalendar(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	ctx, tjsp := firm.Client.Context(), courtref.Ref{Segment: 8, Tribunal: 26}
	d1, err := publications.BusinessDaysWithoutBatch(ctx, firm.Model.ID, tjsp, date.Date{Year: 2026, Month: 11, Day: 27}, date.Date{Year: 2026, Month: 12, Day: 1})
	d2, err2 := publications.BusinessDaysWithoutBatch(ctx, firm.Model.ID, tjsp, date.Date{Year: 2026, Month: 10, Day: 30}, date.Date{Year: 2026, Month: 11, Day: 4})
	if err != nil || err2 != nil || d1 != 1 || d2 != 1 {
		t.Fatalf("d1=%d (%v) d2=%d (%v)", d1, err, d2, err2)
	}
	addTJSPClosure(t, firm, date.Date{Year: 2026, Month: 11, Day: 10})
	d3, err3 := publications.BusinessDaysWithoutBatch(ctx, firm.Model.ID, tjsp, date.Date{Year: 2026, Month: 11, Day: 9}, date.Date{Year: 2026, Month: 11, Day: 12})
	d4, err4 := publications.BusinessDaysWithoutBatch(ctx, firm.Model.ID, courtref.Ref{Segment: 5, Tribunal: 2}, date.Date{Year: 2026, Month: 11, Day: 9}, date.Date{Year: 2026, Month: 11, Day: 12})
	if err3 != nil || err4 != nil || d3 != 1 || d4 != 2 {
		t.Fatalf("d3=%d (%v) d4=%d (%v)", d3, err3, d4, err4)
	}
}

func addTJSPClosure(t *testing.T, firm *tests.Firm, day date.Date) {
	t.Helper()

	court, err := model.Query[models.Court]().WhereEq("segment", 8).WhereEq("tribunal_code", 26).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	tests.Insert(t, firm.Client, &models.CalendarEntry{
		EntryKey: tests.Unique("tjsp"), Revision: 1, IsCurrent: true, FirmID: &firm.Model.ID, Scope: models.ScopeTribunal,
		CourtID: &court.ID, AppliesTo: models.AppliesAll, EntryType: deadlines.EntryNoCourtBusiness,
		StartsOn: day, EndsOn: day, Title: "Suspensão TJSP", LegalBasis: "Provimento CSM", Status: models.EntryActive,
	})
}

func TestFlagsOnlyStaleTribunalsOfTheUsersActiveVisibleCases(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	storeTribunalFixture(t, firm)
	activeCaseWithCNJ(firm, "1000123-35.2024.8.26.0100")
	activeCaseWithCNJ(firm, "0001234-32.2023.5.02.0001")
	sealed := activeCaseWithCNJ(firm, "0005678-10.2024.4.03.6100")
	closedNum := "0000001-19.2024.6.26.0001"
	firm.Case(func(c *models.LegalCase) { c.Title, c.CaseNumber, c.Status = "Encerrado", &closedNum, "closed" })

	wantStaleAcronyms(t, firm, admin.User.ID, 2, []string{"TRT2"}, 3, 1)
	wantStaleAcronyms(t, firm, admin.User.ID, 1, []string{"TRF3", "TRT2"}, 0, 0)
	if err := legalcase.Seal(firm.Client.Context(), &sealed, admin.User.ID); err != nil {
		t.Fatal(err)
	}
	wantStaleAcronyms(t, firm, firm.Lawyer().User.ID, 1, []string{"TRT2"}, 0, 0)
}

func wantStaleAcronyms(t *testing.T, firm *tests.Firm, userID int64, threshold int, want []string, wantDays, wantCases int) {
	t.Helper()
	wantStaleAcronymsOn(t, firm, userID, date.Date{Year: 2026, Month: 12, Day: 4}, threshold, want, wantDays, wantCases)
}

func wantStaleAcronymsOn(t *testing.T, firm *tests.Firm, userID int64, today date.Date, threshold int, want []string, wantDays, wantCases int) {
	t.Helper()

	stale, err := publications.StaleTribunals(firm.Client.Context(), userID, firm.Model.ID, today, threshold)
	if err != nil || len(stale) != len(want) {
		t.Fatalf("stale = %+v, %v", stale, err)
	}
	for i, w := range want {
		if stale[i].Acronym != w {
			t.Fatalf("stale[%d] = %+v, want %q", i, stale[i], w)
		}
	}
	if wantDays > 0 && (*stale[0].BusinessDaysWithoutBatch != wantDays || stale[0].ActiveCases != wantCases) {
		t.Fatalf("stale[0] = %+v", stale[0])
	}
}

func TestTheInboxAndDashboardShowTheWarningPerFirm(t *testing.T) {
	t.Parallel()
	firmA, firmB := tests.TwoFirms(t)
	adminA, adminB := firmA.Admin(), firmB.Admin()
	storeTribunalFixture(t, firmA)
	activeCaseWithCNJ(firmA, "0001234-32.2023.5.02.0001")
	services.From(firmA.Client.Context()).Settings.Djen.FreshnessBusinessDays = 2

	adminA.Client().Get("/erp/juridico/publicacoes").AssertInertia("Erp/Law/Publications/Index").
		AssertProp("stale_tribunals.0.acronym", "TRT2").AssertPropMissing("stale_tribunals.1")
	adminA.Client().Get("/erp").AssertInertia("Erp/Dashboard").
		AssertProp("publication_ops.stale_tribunals.0.acronym", "TRT2")
	adminB.Client().Get("/erp/juridico/publicacoes").AssertPropMissing("stale_tribunals.0")
	adminB.Client().Get("/erp").AssertPropMissing("publication_ops.stale_tribunals.0")
}

func TestFederalTribunalFreshnessSkipsArt62Holidays(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	last := date.Date{Year: 2026, Month: 12, Day: 4}
	tests.Insert(t, firm.Client, &models.DjenTribunal{
		Acronym: "TRF3", Name: "TRF 3ª Região", LastSentOn: &last, CheckedAt: date.Now(firm.Client.Context()),
	})
	activeCaseWithCNJ(firm, "0005678-10.2024.4.03.6100")

	// Dec 7 (Mon) is 1 business day; Dec 8 (Tue, Art. 62 IV) is excluded for Federal courts (4.03).
	wantStaleAcronymsOn(t, firm, admin.User.ID, date.Date{Year: 2026, Month: 12, Day: 9}, 2, nil, 0, 0)
	wantStaleAcronymsOn(t, firm, admin.User.ID, date.Date{Year: 2026, Month: 12, Day: 10}, 2, []string{"TRF3"}, 2, 1)
}
