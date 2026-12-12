package courtevents

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	defaultPeriodDays = 90
	maxPeriodDays     = 366
	maxRows           = 500
	kindHearing       = "hearing"
	kindExamination   = "expert_examination"
)

// Filters are the page's query string.
type Filters struct {
	Kind              *string    `json:"kind"`
	Status            *string    `json:"status"`
	ResponsibleUserID *int64     `json:"responsible_user_id"`
	LegalCaseID       *int64     `json:"legal_case_id"`
	From              *date.Date `json:"from"`
	To                *date.Date `json:"to"`
}

// Rules keeps the kind to the two record kinds.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Kind, rule.In("all", kindHearing, kindExamination)),
		rule.Field(&f.Status, rule.Max(20)),
	)
}

// Index renders Erp/Law/Hearings/Index: upcoming hearings and expert
// examinations across the cases the member may see.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewCourtEvents()); err != nil {
		return web.Fail(err)
	}
	filters, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := indexPage(r, filters)
	if err != nil {
		return web.Fail(err)
	}

	return pages.Render(r, page)
}

// period is the listed range: from today for 90 days unless the member chose
// one, never longer than a year.
func (f Filters) period(today date.Date) (date.Date, date.Date) {
	start := today
	if f.From != nil {
		start = *f.From
	}
	end := start.AddDays(defaultPeriodDays)
	if f.To != nil {
		end = *f.To
	}
	if end.Before(start) {
		end = start
	}
	if limit := start.AddDays(maxPeriodDays); end.After(limit) {
		end = limit
	}

	return start, end
}

// visibleLabels are the cases the member may see and the names that label them.
func visibleLabels(r *web.Request) ([]legalcase.CaseOption, labels, error) {
	viewer, err := legalcase.RequireViewer(r)
	if err != nil {
		return nil, labels{}, err
	}
	cases, err := viewer.VisibleCases(r)
	if err != nil {
		return nil, labels{}, err
	}
	l, err := labelsFor(r, tenancy.FirmID(r), cases)

	return cases, l, err
}

func indexPage(r *web.Request, f Filters) (pages.CourtEvents, error) {
	cases, l, err := visibleLabels(r)
	if err != nil {
		return pages.CourtEvents{}, err
	}
	today := agenda.Today(r)
	start, end := f.period(today)
	listed, err := listed(r, f, scopeOf(cases, start, end), l)
	if err != nil {
		return pages.CourtEvents{}, err
	}

	return pages.CourtEvents{
		Firm: *tenancy.CurrentFirm(r), Filters: f.echo(), Period: pages.CourtEventPeriod{Start: start, End: end}, Today: today,
		Hearings: listed.hearings, Examinations: listed.examinations, Cases: caseOptions(cases), Members: l.members,
		DerivedRules: models.ExaminationRules, Permissions: permissionsOf(r),
	}, nil
}

func (f Filters) echo() pages.CourtEventFilters {
	return pages.CourtEventFilters{Kind: f.Kind, Status: f.Status, ResponsibleUserID: f.ResponsibleUserID, LegalCaseID: f.LegalCaseID, From: f.From, To: f.To}
}

func permissionsOf(r *web.Request) pages.CourtEventPermissions {
	return pages.CourtEventPermissions{
		CanManage: tenancy.Can(r, policies.PermissionCasesManage), CanCreateDeadlines: tenancy.Can(r, policies.PermissionCasesManage),
	}
}
