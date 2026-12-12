package calendar

import (
	"cmp"
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// maxEntries bounds the list of one year.
const maxEntries = 1000

// Filters are the calendar's query string.
type Filters struct {
	CourtID *int64 `json:"court_id"`
	Year    *int   `json:"year"`
}

// Index renders Erp/Law/Calendar/Index.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewCalendar()); err != nil {
		return web.Fail(err)
	}
	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	year := cmp.Or(deref(filters.Year), agenda.Today(r).Year)
	page, err := indexPage(r, filters.CourtID, year)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

// deref is the value of an optional number, zero when absent.
func deref(v *int) int {
	if v == nil {
		return 0
	}

	return *v
}

func indexPage(r *web.Request, courtID *int64, year int) (pages.CalendarIndex, error) {
	entries, err := yearEntries(r, courtID, year)
	if err != nil {
		return pages.CalendarIndex{}, err
	}
	courts, err := models.CourtOptions(r)
	if err != nil {
		return pages.CalendarIndex{}, err
	}
	pending, err := models.PendingSuggestions(r, tenancy.FirmID(r))
	if err != nil {
		return pages.CalendarIndex{}, err
	}

	return pages.CalendarIndex{
		Firm: *tenancy.CurrentFirm(r), Entries: entryRows(entries, courts), Courts: courts,
		Filters: pages.CalendarFilters{CourtID: courtID, Year: year}, PendingSuggestions: len(pending),
		CanManage: auth.Authorize(r, policies.ManageCalendar()) == nil,
	}, nil
}

// yearEntries are the active and revoked current entries of the firm and the
// global reference data that meet the year, narrowed to a court's scopes.
func yearEntries(r *web.Request, courtID *int64, year int) ([]models.CalendarEntry, error) {
	start, end := date.Date{Year: year, Month: 1, Day: 1}, date.Date{Year: year, Month: 12, Day: 31}
	q := model.Query[models.CalendarEntry]().WhereEq("is_current", true).
		WhereIn("status", []string{string(models.EntryActive), string(models.EntryRevoked)}).
		WhereRaw("(firm_id IS NULL OR firm_id = ?)", tenancy.FirmID(r)).WhereRaw("starts_on <= ? AND ends_on >= ?", end, start)
	if courtID != nil {
		court, err := model.Query[models.Court]().WhereEq("id", *courtID).First(r)
		if errors.Is(err, sql.ErrNoRows) {
			return nil, auth.DenyAsNotFound()
		}
		if err != nil {
			return nil, err
		}
		q = q.WhereRaw("(scope = 'national' OR (scope = 'segment' AND segment = ?) OR court_id = ?)", court.Segment, court.ID)
	}

	return q.OrderBy("starts_on").OrderBy("id").Limit(maxEntries).Get(r)
}
