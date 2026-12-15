package feature_test

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/httpclienttest"
	"go.laravel.com/model"

	appconfig "github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/tjspcalendar"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

func tjspFixture(t *testing.T, name string) json.RawMessage {
	t.Helper()
	body, err := os.ReadFile(filepath.Join("..", "fixtures", "tjsp", name))
	if err != nil {
		t.Fatal(err)
	}

	return body
}

func fakeTJSP(t *testing.T, firm *tests.Firm) *httpclienttest.Fake {
	t.Helper()
	fake := httpclienttest.New(firm.Client).PreventStrayRequests()
	fake.Respond("tjsp.jus.br/AutoComplete/ListarMunicipios", httpclienttest.JSON(tjspFixture(t, "municipios.json")))
	fake.Respond("tjsp.jus.br/CanaisComunicacao/Feriados/PesquisarFeriados*", httpclienttest.JSON(tjspFixture(t, "feriados_2026.json")))
	fake.Respond("tjsp.jus.br/CanaisComunicacao/Feriados/PesquisarSuspensoes*", httpclienttest.JSON(tjspFixture(t, "suspensoes_2026.json")))

	return fake
}

func tjspEnabledCfg() appconfig.TJSPCalendar {
	return appconfig.TJSPCalendar{ImportEnabled: true, Municipalities: []string{"São Paulo"}}
}

func findImportedTJSP(t *testing.T, ctx context.Context, fragment string) models.CalendarEntry {
	t.Helper()
	entries, err := model.Query[models.CalendarEntry]().WhereEq("import_source", tjspcalendar.ImportSource).Get(ctx)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range entries {
		if strings.Contains(e.Title, fragment) {
			return e
		}
	}
	t.Fatalf("imported row containing %q not found", fragment)

	return models.CalendarEntry{}
}

func TestTheDataFieldIsParsedNotTheEpoch(t *testing.T) {
	t.Parallel()
	s, e, ok := tjspcalendar.ParseDateRange("09/07/2026")
	if !ok || s != ymd(2026, 7, 9) || e != ymd(2026, 7, 9) {
		t.Fatalf("single date = (%v, %v, %v)", s, e, ok)
	}
	s, e, ok = tjspcalendar.ParseDateRange("22/06/2026 a 26/06/2026")
	if !ok || s != ymd(2026, 6, 22) || e != ymd(2026, 6, 26) {
		t.Fatalf("range = (%v, %v, %v)", s, e, ok)
	}
	if _, _, ok := tjspcalendar.ParseDateRange("31/02/2026"); ok {
		t.Fatal("invalid date 31/02/2026 parsed")
	}
	if _, _, ok := tjspcalendar.ParseDateRange("26/06/2026 a 22/06/2026"); ok {
		t.Fatal("reversed range parsed")
	}
	if got := tjspcalendar.Normalize("Suspensão  dos   prazos"); got != "SUSPENSAO DOS PRAZOS" {
		t.Fatalf("Normalize = %q", got)
	}
}

func TestOnlyTheArticle220WindowIsDropped(t *testing.T) {
	t.Parallel()
	suspension := tjspcalendar.Normalize("SUSPENSÃO DOS PRAZOS PROCESSUAIS (ART. 220 DO CPC)")
	if !tjspcalendar.IsArticle220Window(ymd(2026, 1, 7), ymd(2026, 1, 20), suspension) {
		t.Fatal("expected 07-20/01 suspension to be dropped")
	}
	closure := tjspcalendar.Normalize("SUSPENSÃO DO EXPEDIENTE NO FÓRUM")
	if tjspcalendar.IsArticle220Window(ymd(2026, 1, 8), ymd(2026, 1, 8), closure) {
		t.Fatal("expected court closure inside window to be kept")
	}
	if tjspcalendar.IsArticle220Window(ymd(2026, 1, 21), ymd(2026, 1, 22), suspension) {
		t.Fatal("expected post-20/01 suspension to be kept")
	}
}

func TestImportCreatesGlobalSuggestionsAndDedupes(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()
	if _, err := db.Exec(ctx, `DELETE FROM calendar_entries`); err != nil {
		t.Fatal(err)
	}
	tjsp, fake := seededCourt(t, firm, 8, 26), fakeTJSP(t, firm)
	first, err := tjspcalendar.Import(ctx, tjspEnabledCfg(), []int{2026})
	if err != nil || first != (tjspcalendar.ImportReport{Created: 7, Duplicates: 2, Art220Dropped: 1, Unparseable: 1}) {
		t.Fatalf("first report = %+v, err=%v", first, err)
	}
	fake.AssertSent(func(r *httpclienttest.Request) bool {
		return containsAll(r.URL, "PesquisarFeriados", "codigoMunicipio=7066", "ano=2026")
	})
	assertAllSuggested(t, ctx)
	assertImportedFields(t, ctx, tjsp.ID)
	assertSecondImportIdempotent(t, ctx)
}

func assertSecondImportIdempotent(t *testing.T, ctx context.Context) {
	t.Helper()
	second, err := tjspcalendar.Import(ctx, tjspEnabledCfg(), []int{2026})
	if err != nil || second.Created != 0 || second.Duplicates != 9 {
		t.Fatalf("second report = %+v, err=%v", second, err)
	}
}

func assertAllSuggested(t *testing.T, ctx context.Context) {
	t.Helper()
	all, err := model.Query[models.CalendarEntry]().WhereEq("import_source", tjspcalendar.ImportSource).Get(ctx)
	if err != nil {
		t.Fatal(err)
	}
	for _, e := range all {
		if e.Status != models.EntrySuggested || e.FirmID != nil || e.StartsOn == (date.Date{Year: 2026, Month: time.January, Day: 7}) {
			t.Fatalf("unexpected entry %+v", e)
		}
	}
}

func assertImportedFields(t *testing.T, ctx context.Context, tjspID int64) {
	t.Helper()
	dataMagna := findImportedTJSP(t, ctx, "DATA MAGNA")
	if dataMagna.StartsOn != ymd(2026, 7, 9) || dataMagna.Scope != models.ScopeTribunal || dataMagna.CourtID == nil || *dataMagna.CourtID != tjspID {
		t.Fatalf("dataMagna = %+v", dataMagna)
	}
	if municipal := findImportedTJSP(t, ctx, "FUNDAÇÃO DA CIDADE"); municipal.Scope != models.ScopeUnit || municipal.CourtUnitID == nil {
		t.Fatalf("municipal = %+v", municipal)
	}
	santana := findImportedTJSP(t, ctx, "SANTANA")
	if santana.EntryType != deadlines.EntryDeadlineSuspension || santana.StartsOn != ymd(2026, 6, 22) || santana.EndsOn != ymd(2026, 6, 26) || santana.AppliesTo != models.AppliesAll {
		t.Fatalf("santana = %+v", santana)
	}
	if recess := findImportedTJSP(t, ctx, "RECESSO"); recess.EntryType != deadlines.EntryRecess {
		t.Fatalf("recess = %+v", recess)
	}
	if cnj := findImportedTJSP(t, ctx, "551/2026"); cnj.Scope != models.ScopeNational || cnj.CourtID != nil {
		t.Fatalf("cnj = %+v", cnj)
	}
}

func TestRowsAlreadySeededAsActiveAreNotSuggestedAgain(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()
	_ = fakeTJSP(t, firm)

	report, err := tjspcalendar.Import(ctx, tjspEnabledCfg(), []int{2026})
	if err != nil || report.Created != 2 {
		t.Fatalf("report = %+v, err=%v, want Created=2", report, err)
	}
	n, err := model.Query[models.CalendarEntry]().WhereEq("import_source", tjspcalendar.ImportSource).WhereEq("starts_on", ymd(2026, 7, 9)).Count(ctx)
	if err != nil || n != 0 {
		t.Fatalf("unexpected suggested Data Magna: count=%d err=%v", n, err)
	}
}

func TestTheTJSPImportJobDoesNothingWhileDisabled(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	fake := httpclienttest.New(firm.Client).PreventStrayRequests()

	firm.Client.Attempt(jobs.ImportTJSPCalendar{}).AssertSucceeded()

	fake.AssertNothingSent()
}
