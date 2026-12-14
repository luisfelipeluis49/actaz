package feature_test

import (
	"crypto/sha256"
	"encoding/hex"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/httpclienttest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/tests"
)

type cadernoWorld struct {
	a, b           *tests.Firm
	adminA, adminB *tests.Member
	caseA          models.LegalCase
}

func newCadernoWorld(t *testing.T) cadernoWorld {
	t.Helper()

	a, b := tests.TwoFirms(t)
	adminA, adminB := a.Admin(), b.Admin()
	adminA.OAB("999001", "SP")
	number := pubCaseNumber
	caseA := a.Case(func(c *models.LegalCase) { c.Title, c.CaseNumber = "Ação de Cobrança A", &number })

	return cadernoWorld{a: a, b: b, adminA: adminA, adminB: adminB, caseA: caseA}
}

func cadernoZIP(items []map[string]any) ([]byte, string) {
	zip := publications.BuildTestZip([]publications.TestZipPage{{
		Name: "TJSP-D-2026-12-02_1.json", Page: map[string]any{"count": len(items), "items": items},
	}})
	sum := sha256.Sum256(zip)

	return zip, hex.EncodeToString(sum[:])
}

func cadernoSourceWith(items []map[string]any) *publications.FakeCadernoSource {
	zip, sha := cadernoZIP(items)

	return publications.NewFakeCadernoSource().WithFile("TJSP", zip, uint64(len(items)), sha)
}

func importFirstFixtureItem(t *testing.T, firm *tests.Firm) {
	t.Helper()

	raw, ok := publications.ParseItem(djenFixture(t, "comunicacao.json")[0])
	if !ok {
		t.Fatal("invalid fixture item")
	}
	if _, err := publications.ImportItems(firm.Client.Context(), publications.DJENKey, firm.Model.ID, []publications.Raw{raw}); err != nil {
		t.Fatal(err)
	}
}

func cadernoDate() date.Date { return date.Date{Year: 2026, Month: 12, Day: 2} }

func TestImportsOnlyWhatTheTargetedQueriesMissedAndDiscardsTheRest(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	importFirstFixtureItem(t, w.a)

	runs, err := publications.ReconcileTribunal(w.a.Client.Context(), cadernoSourceWith(djenFixture(t, "comunicacao.json")), "TJSP", cadernoDate(), []int64{w.a.Model.ID, w.b.Model.ID})
	if err != nil || len(runs) != 2 {
		t.Fatalf("runs = %d, %v", len(runs), err)
	}
	wantFirstFirmRun(t, w, runs[0])
	wantSecondFirmRun(t, w, runs[1])
	again, err := publications.ReconcileTribunal(w.a.Client.Context(), cadernoSourceWith(djenFixture(t, "comunicacao.json")), "TJSP", cadernoDate(), []int64{w.a.Model.ID})
	if err != nil || again[0].ItemsAlreadyImported != 2 || again[0].ItemsMissed != 0 {
		t.Fatalf("second pass = %+v, %v", again, err)
	}
}

func wantFirstFirmRun(t *testing.T, w cadernoWorld, a models.CadernoRun) {
	t.Helper()

	if a.Status != models.CadernoRunOK || a.HashOK == nil || !*a.HashOK || a.ItemsScanned != 3 ||
		a.ItemsMatched != 2 || a.MatchedByCNJ != 1 || a.MatchedByOAB != 1 || a.ItemsAlreadyImported != 1 || a.ItemsMissed != 1 || a.Bytes <= 0 {
		t.Fatalf("run A = %+v", a)
	}
	if storedPub(t, w.a, "900000002") == nil || storedPub(t, w.a, "900000003") != nil {
		t.Fatal("missed item must be stored and third-party item discarded")
	}
}

func wantSecondFirmRun(t *testing.T, w cadernoWorld, b models.CadernoRun) {
	t.Helper()

	if b.FirmID != w.b.Model.ID || b.ItemsScanned != 3 || b.ItemsMatched != 0 || b.ItemsMissed != 0 {
		t.Fatalf("run B = %+v", b)
	}
	if n, err := model.Query[models.Publication]().WhereEq("firm_id", w.b.Model.ID).Count(w.b.Client.Context()); err != nil || n != 0 {
		t.Fatalf("firm B pubs = %d, %v", n, err)
	}
}

func TestACadernoCopyNeverRevisesAnAlreadyImportedPublication(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	importFirstFixtureItem(t, w.a)
	before := revisionCount(t, w.a)

	items := djenFixture(t, "comunicacao.json")
	items[0]["texto"] = "Texto sintético diferente na cópia do caderno."
	if _, err := publications.ReconcileTribunal(w.a.Client.Context(), cadernoSourceWith(items), "TJSP", cadernoDate(), []int64{w.a.Model.ID}); err != nil {
		t.Fatal(err)
	}
	if got := revisionCount(t, w.a); got != before {
		t.Fatalf("revisions = %d, want %d", got, before)
	}
}

func TestAHashMismatchImportsNothing(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	items := djenFixture(t, "comunicacao.json")
	zip, _ := cadernoZIP(items)
	src := publications.NewFakeCadernoSource().WithFile("TJSP", zip, uint64(len(items)), strings.Repeat("0", 64))

	runs, err := publications.ReconcileTribunal(w.a.Client.Context(), src, "TJSP", cadernoDate(), []int64{w.a.Model.ID})
	if err != nil || runs[0].Status != models.CadernoRunHashMismatch || runs[0].HashOK == nil || *runs[0].HashOK || runs[0].ItemsMissed != 0 {
		t.Fatalf("runs = %+v, %v", runs, err)
	}
	if n, err := model.Query[models.Publication]().WhereEq("firm_id", w.a.Model.ID).Count(w.a.Client.Context()); err != nil || n != 0 {
		t.Fatalf("pubs = %d, %v", n, err)
	}
}

func TestABrokenFileOrAnEmptyDayIsRecorded(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	garbage := []byte("definitely not a zip")
	sum := sha256.Sum256(garbage)
	src := publications.NewFakeCadernoSource().WithFile("TJSP", garbage, 3, hex.EncodeToString(sum[:]))

	failed, err := publications.ReconcileTribunal(w.a.Client.Context(), src, "TJSP", cadernoDate(), []int64{w.a.Model.ID})
	if err != nil || failed[0].Status != models.CadernoRunFailed || failed[0].Error == nil || *failed[0].Error != "not a ZIP file" {
		t.Fatalf("failed = %+v, %v", failed, err)
	}
	empty, err := publications.ReconcileTribunal(w.a.Client.Context(), src, "TRT2", cadernoDate(), []int64{w.a.Model.ID})
	if err != nil || empty[0].Status != models.CadernoRunEmpty || empty[0].Error != nil {
		t.Fatalf("empty = %+v, %v", empty, err)
	}
}

func TestSealedCasesStillMatchByCNJNumber(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	if err := legalcase.Seal(w.a.Client.Context(), &w.caseA, w.adminA.User.ID); err != nil {
		t.Fatal(err)
	}

	runs, err := publications.ReconcileTribunal(w.a.Client.Context(), cadernoSourceWith(djenFixture(t, "comunicacao.json")), "TJSP", cadernoDate(), []int64{w.a.Model.ID})
	if err != nil || runs[0].MatchedByCNJ != 1 || storedPub(t, w.a, "900000001") == nil {
		t.Fatalf("runs = %+v, %v", runs, err)
	}
}

func TestTribunalsComeFromEachFirmsActiveCases(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	activeCaseWithCNJ(w.b, "0001234-32.2023.5.02.0001")
	closed := "5000001-34.2025.4.03.6100"
	w.b.Case(func(c *models.LegalCase) { c.Title, c.CaseNumber, c.Status = "Encerrado B", &closed, "closed" })

	got, err := publications.TribunalsByFirm(w.a.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Contains(got["TJSP"], w.a.Model.ID) || !slices.Contains(got["TRT2"], w.b.Model.ID) || len(got["TRF3"]) != 0 {
		t.Fatalf("tribunals = %+v", got)
	}
}

func TestTurningTheImportOnNeverDownloadsCadernos(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	httpFake := httpclienttest.New(w.a.Client).PreventStrayRequests()
	services.From(w.a.Client.Context()).Settings.Djen.ImportEnabled = true

	w.a.Client.Attempt(jobs.ReconcileCadernos{}).AssertSucceeded()

	httpFake.AssertNothingSent()
	if n, err := model.Query[models.CadernoRun]().WhereEq("firm_id", w.a.Model.ID).Count(w.a.Client.Context()); err != nil || n != 0 {
		t.Fatalf("runs = %d, %v", n, err)
	}
}

func TestAdministratorsSeeTheirFirmsRuns(t *testing.T) {
	t.Parallel()
	w := newCadernoWorld(t)
	if _, err := publications.ReconcileTribunal(w.a.Client.Context(), cadernoSourceWith(djenFixture(t, "comunicacao.json")), "TJSP", cadernoDate(), []int64{w.a.Model.ID}); err != nil {
		t.Fatal(err)
	}
	w.adminA.Client().Get("/erp/juridico/reconciliacao-cadernos").AssertInertia("Erp/Law/Publications/Cadernos").
		AssertProp("runs.0.tribunal", "TJSP").AssertProp("runs.0.items_missed", float64(2)).AssertPropMissing("runs.1")
	w.adminA.Client().Get("/erp/juridico/publicacoes").AssertProp("can_audit", true)
	w.adminB.Client().Get("/erp/juridico/reconciliacao-cadernos").AssertPropMissing("runs.0")
	lawyer := w.a.Lawyer().Client()
	tests.AssertForbidden(t, lawyer.Get("/erp/juridico/reconciliacao-cadernos"))
	lawyer.Get("/erp/juridico/publicacoes").AssertProp("can_audit", false)
}
