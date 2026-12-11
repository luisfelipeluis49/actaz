package agenda

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	support "github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// CRM, Law and ADM open the one shared board with their area preselected.
func CRM(r *web.Request) *web.Response { return index(r, models.AreaCRM) }

// Law opens the board for the Jurídico area.
func Law(r *web.Request) *web.Response { return index(r, models.AreaLaw) }

// ADM opens the board for the ADM area.
func ADM(r *web.Request) *web.Response { return index(r, models.AreaADM) }

func index(r *web.Request, routeArea models.Area) *web.Response {
	if err := auth.Authorize(r, policies.ViewAgenda()); err != nil {
		return web.Fail(err)
	}
	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildPage(r, filters, routeArea)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

// buildPage loads the scope, the board and the merged items for one request.
func buildPage(r *web.Request, f Filters, routeArea models.Area) (pages.AgendaIndex, error) {
	scope, picks, err := newScope(r, f, routeArea)
	if err != nil {
		return pages.AgendaIndex{}, err
	}
	today := support.Today(r)
	start, end := rangeOf(f, today)
	tasks, items, err := boardData(r, scope, f, start, end)
	if err != nil {
		return pages.AgendaIndex{}, err
	}

	return pages.AgendaIndex{
		Firm: *tenancy.CurrentFirm(r), RouteArea: string(routeArea), Filters: applied(f, scope, routeArea),
		Range: pages.DateRange{Start: start, End: end}, Today: today, Tasks: tasks, Items: items,
		Members: picks.members, Cases: picks.cases, CurrentUserID: scope.Viewer.UserID, Permissions: permissionsOf(r, scope),
	}, nil
}

// boardData reads the Kanban cards and the merged items of the range.
func boardData(r *web.Request, scope support.Scope, f Filters, start, end date.Date) ([]support.TaskCard, []support.Item, error) {
	tasks, err := support.BoardTasks(r, scope, f.From, f.To)
	if err != nil {
		return nil, nil, err
	}
	items, err := support.Collect(r, scope, start, end)

	return tasks, items, err
}

func permissionsOf(r *web.Request, scope support.Scope) pages.AgendaPermissions {
	return pages.AgendaPermissions{
		CanManage: tenancy.Can(r, policies.PermissionAgendaManage), CanViewCases: scope.Viewer.CanViewCases,
	}
}

func rangeOf(f Filters, today date.Date) (date.Date, date.Date) {
	if f.layout() == viewWeek {
		anchor := today
		if f.Week != nil {
			anchor = *f.Week
		}

		return support.WeekOf(anchor)
	}

	return support.ListRange(f.From, f.To, today)
}

func applied(f Filters, scope support.Scope, routeArea models.Area) pages.AgendaFilters {
	return pages.AgendaFilters{
		Area: f.areaOr(routeArea), View: string(f.layout()), Assignee: f.Assignee,
		From: f.From, To: f.To, LegalCaseID: scope.LegalCaseID, Week: f.Week,
	}
}
