// Package tjspcalendar imports TJSP's "Expediente Forense" holidays and
// suspensions as global calendar suggestions (#25, ADR 0012).
package tjspcalendar

import (
	"context"
	"encoding/json"
	"fmt"
	"net/url"
	"strconv"
	"time"

	"go.laravel.com/httpclient"
	"go.laravel.com/model"

	appconfig "github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
)

const (
	// ImportSource identifies suggestions imported from TJSP's JSON feed.
	ImportSource = "tjsp_json"
	// BaseURL is the TJSP portal origin.
	BaseURL  = "https://www.tjsp.jus.br"
	feedPage = "https://www.tjsp.jus.br/CanaisComunicacao/Feriados/ExpedienteForense"
)

// FeedKind selects one of the two TJSP Expediente Forense endpoints.
type FeedKind int

const (
	// FeedHolidays queries PesquisarFeriados.
	FeedHolidays FeedKind = iota
	// FeedSuspensions queries PesquisarSuspensoes.
	FeedSuspensions
)

func (k FeedKind) path() string {
	if k == FeedHolidays {
		return "/CanaisComunicacao/Feriados/PesquisarFeriados"
	}

	return "/CanaisComunicacao/Feriados/PesquisarSuspensoes"
}

func (k FeedKind) key() string {
	if k == FeedHolidays {
		return "feriado"
	}

	return "suspensao"
}

// ImportReport counts the outcome of one TJSP import run.
type ImportReport struct {
	Created       int
	Duplicates    int
	Art220Dropped int
	Unparseable   int
}

type municipality struct {
	Code int64  `json:"Codigo"`
	Name string `json:"Descricao"`
}

type envelope struct {
	Data []row `json:"data"`
}

type row struct {
	Description string  `json:"Descricao"`
	Date        string  `json:"Data"`
	DJE         *string `json:"DJE"`
}

// Import fetches the given years for every configured municipality and stores
// new entries as global suggestions. Does nothing unless cfg.ImportEnabled.
func Import(ctx context.Context, cfg appconfig.TJSPCalendar, years []int) (ImportReport, error) {
	var report ImportReport
	if !cfg.ImportEnabled {
		return report, nil
	}
	tjsp, err := models.CourtFor(ctx, courtref.Ref{Segment: 8, Tribunal: 26})
	if err != nil || tjsp == nil {
		return report, err
	}
	seen := map[string]struct{}{}
	for _, name := range cfg.Municipalities {
		if err := importMunicipality(ctx, name, tjsp, years, seen, &report); err != nil {
			return report, err
		}
	}

	return report, nil
}

func importMunicipality(ctx context.Context, name string, tjsp *models.Court, years []int, seen map[string]struct{}, report *ImportReport) error {
	muni, found, err := findMunicipality(ctx, name)
	if err != nil || !found {
		return err
	}
	comarca, err := models.FindOrCreateComarca(ctx, tjsp, "Comarca de "+muni.Name, strconv.FormatInt(muni.Code, 10))
	if err != nil {
		return err
	}
	for _, year := range years {
		if err := importYear(ctx, muni, tjsp, comarca, year, seen, report); err != nil {
			return err
		}
	}

	return nil
}

func importYear(ctx context.Context, muni municipality, tjsp *models.Court, comarca models.CourtUnit, year int, seen map[string]struct{}, report *ImportReport) error {
	for _, kind := range []FeedKind{FeedHolidays, FeedSuspensions} {
		rows, err := fetch(ctx, kind, muni, year)
		if err != nil {
			return err
		}
		for _, item := range rows {
			if err := store(ctx, kind, item, muni, tjsp, comarca, seen, report); err != nil {
				return err
			}
		}
	}

	return nil
}

func findMunicipality(ctx context.Context, name string) (municipality, bool, error) {
	res, err := httpclient.Form(url.Values{"texto": {name}}).AcceptJSON().Timeout(30*time.Second).
		Post(ctx, BaseURL+"/AutoComplete/ListarMunicipios")
	if err != nil {
		return municipality{}, false, err
	}
	if err := checkStatus(res, "ListarMunicipios"); err != nil {
		return municipality{}, false, err
	}
	var found []municipality
	if err := json.Unmarshal(res.Body, &found); err != nil {
		return municipality{}, false, err
	}

	return matchMunicipality(found, name)
}

func matchMunicipality(found []municipality, name string) (municipality, bool, error) {
	wanted := Normalize(name)
	for _, m := range found {
		if Normalize(m.Name) == wanted {
			return m, true, nil
		}
	}

	return municipality{}, false, nil
}

func fetch(ctx context.Context, kind FeedKind, muni municipality, year int) ([]row, error) {
	q := url.Values{"nomeMunicipio": {muni.Name}, "codigoMunicipio": {strconv.FormatInt(muni.Code, 10)}, "ano": {strconv.Itoa(year)}}
	res, err := httpclient.AcceptJSON().Timeout(30*time.Second).Query(q).Get(ctx, BaseURL+kind.path())
	if err != nil {
		return nil, err
	}
	if err := checkStatus(res, kind.key()); err != nil {
		return nil, err
	}
	var env envelope
	if err := json.Unmarshal(res.Body, &env); err != nil {
		return nil, err
	}

	return env.Data, nil
}

func checkStatus(res *httpclient.Response, op string) error {
	if res.Status < 200 || res.Status > 299 {
		return fmt.Errorf("tjspcalendar: %s returned HTTP %d", op, res.Status)
	}

	return nil
}

func store(ctx context.Context, kind FeedKind, item row, muni municipality, tjsp *models.Court, comarca models.CourtUnit, seen map[string]struct{}, report *ImportReport) error {
	startsOn, endsOn, ok := ParseDateRange(item.Date)
	if !ok {
		report.Unparseable++
		return nil
	}
	text := Normalize(item.Description)
	if kind == FeedSuspensions && IsArticle220Window(startsOn, endsOn, text) {
		report.Art220Dropped++
		return nil
	}
	scope := classifyScope(text)
	extID := externalID(kind, scope, muni.Code, item.Date, text)
	if skip, err := isDuplicate(ctx, extID, seen, report); err != nil || skip {
		return err
	}

	return insertSuggestion(ctx, kind, item, text, scope, startsOn, endsOn, extID, muni, tjsp, comarca, report)
}

func isDuplicate(ctx context.Context, extID string, seen map[string]struct{}, report *ImportReport) (bool, error) {
	if _, ok := seen[extID]; ok {
		report.Duplicates++
		return true, nil
	}
	seen[extID] = struct{}{}
	dup, err := alreadyImported(ctx, extID)
	if err == nil && dup {
		report.Duplicates++
	}

	return dup, err
}

func alreadyImported(ctx context.Context, extID string) (bool, error) {
	n, err := model.Query[models.CalendarEntry]().
		WhereEq("import_source", ImportSource).
		WhereEq("import_external_id", extID).
		Count(ctx)

	return n > 0, err
}
