package courtevents

import (
	"context"
	"strings"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// scope is what a listing covers: the visible cases and the local period.
type scope struct {
	caseIDs    []int64
	start, end date.Date
}

func scopeOf(cases []legalcase.CaseOption, start, end date.Date) scope {
	ids := make([]int64, 0, len(cases))
	for _, c := range cases {
		ids = append(ids, c.ID)
	}

	return scope{caseIDs: ids, start: start, end: end}
}

// listing is the two lists the page shows.
type listing struct {
	hearings     []pages.HearingView
	examinations []pages.ExaminationView
}

// listed loads each kind unless the filter excludes it. Without visible cases
// there is nothing to list.
func listed(ctx context.Context, f Filters, s scope, l labels) (listing, error) {
	out := listing{hearings: []pages.HearingView{}, examinations: []pages.ExaminationView{}}
	if len(s.caseIDs) == 0 {
		return out, nil
	}
	var err error
	if f.includes(kindHearing) {
		out.hearings, err = listedHearings(ctx, f, s, l)
	}
	if err == nil && f.includes(kindExamination) {
		out.examinations, err = listedExaminations(ctx, f, s, l)
	}

	return out, err
}

// includes tells whether the kind filter leaves the kind in.
func (f Filters) includes(kind string) bool {
	return f.Kind == nil || *f.Kind == "all" || *f.Kind == kind
}

func listedHearings(ctx context.Context, f Filters, s scope, l labels) ([]pages.HearingView, error) {
	rows, err := hearingsOf(ctx, f, s)

	return hearingViews(rows, l), err
}

func listedExaminations(ctx context.Context, f Filters, s scope, l labels) ([]pages.ExaminationView, error) {
	rows, err := examinationsOf(ctx, f, s)

	return examinationViews(rows, l), err
}

// narrow adds the status, member and case filters both kinds share.
func narrow[T any](q *model.Builder[T], f Filters) *model.Builder[T] {
	if f.Status != nil {
		q = q.WhereEq("status", *f.Status)
	}
	if f.ResponsibleUserID != nil {
		q = q.WhereEq("responsible_user_id", *f.ResponsibleUserID)
	}
	if f.LegalCaseID != nil {
		q = q.WhereEq("legal_case_id", *f.LegalCaseID)
	}

	return q
}

func hearingsOf(ctx context.Context, f Filters, s scope) ([]models.Hearing, error) {
	from, to := agenda.DayStart(s.start), agenda.DayStart(s.end.AddDays(1))
	q := model.Query[models.Hearing]().Scope(tenancy.InCurrentFirm[models.Hearing](ctx)).WhereIn("legal_case_id", s.caseIDs).
		WhereRaw("starts_at >= ? AND starts_at < ?", from, to)

	return narrow(q, f).OrderBy("starts_at").OrderBy("id").Limit(maxRows).Get(ctx)
}

// examinationsOf lists the examinations dated in the period (the examination
// or the report due date), plus the open ones with no date at all.
func examinationsOf(ctx context.Context, f Filters, s scope) ([]models.ExpertExamination, error) {
	from, to := agenda.DayStart(s.start), agenda.DayStart(s.end.AddDays(1))
	q := model.Query[models.ExpertExamination]().Scope(tenancy.InCurrentFirm[models.ExpertExamination](ctx)).WhereIn("legal_case_id", s.caseIDs).
		WhereRaw(strings.Join([]string{
			"((examination_at >= ? AND examination_at < ?)",
			"(report_due_on >= ? AND report_due_on <= ?)",
			"(examination_at IS NULL AND report_due_on IS NULL AND status <> 'concluded'))",
		}, " OR "), from, to, s.start, s.end)

	return narrow(q, f).OrderBy("examination_at").OrderBy("report_due_on").OrderBy("id").Limit(maxRows).Get(ctx)
}
