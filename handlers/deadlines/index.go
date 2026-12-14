package deadlines

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/publicationreviews"
	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/agenda"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const (
	upcomingBusinessDays = 5
	maxRows              = 500
)

// Filters are the list's query string.
type Filters struct {
	AssigneeID     *int64  `json:"assignee_id"`
	LegalCaseID    *int64  `json:"legal_case_id"`
	WorkflowStatus *string `json:"workflow_status"`
}

// Index renders Erp/Law/Deadlines/Index: the firm's open deadlines on cases the
// member may see.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewDeadlines()); err != nil {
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

func indexPage(r *web.Request, filters Filters) (pages.Deadlines, error) {
	rows, err := openDeadlines(r, filters)
	if err != nil {
		return pages.Deadlines{}, err
	}
	cases, err := firmCases(r)
	if err != nil {
		return pages.Deadlines{}, err
	}
	members, err := team.Members(r, tenancy.FirmID(r))
	if err != nil {
		return pages.Deadlines{}, err
	}

	return assemble(r, filters, rows, cases, members)
}

func assemble(r *web.Request, filters Filters, rows []models.Deadline, cases []pages.DeadlineCase, members []team.MemberOption) (pages.Deadlines, error) {
	today := agenda.Today(r)
	list, err := listRows(r, rows, cases, members, today)
	if err != nil {
		return pages.Deadlines{}, err
	}
	reviews, err := reviewRows(r, cases)
	if err != nil {
		return pages.Deadlines{}, err
	}
	flagged, err := publicationreviews.PendingRows(r)

	return pages.Deadlines{
		Firm: *tenancy.CurrentFirm(r), Deadlines: list, Cases: cases, Members: members,
		Filters: pages.DeadlineFilters(filters), Today: today, CanManage: auth.Authorize(r, policies.CreateDeadline()) == nil,
		Reviews: reviews, PublicationReviews: flagged,
	}, err
}

func openDeadlines(ctx context.Context, f Filters) ([]models.Deadline, error) {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return nil, err
	}
	visible, args := viewer.VisibleCaseIDs(ctx)
	q := model.Query[models.Deadline]().WhereEq("firm_id", viewer.FirmID).WhereNull("completed_at").WhereNull("cancelled_at").
		WhereRaw("legal_case_id IN ("+visible+")", args...)
	if f.AssigneeID != nil {
		q = q.WhereEq("assignee_id", *f.AssigneeID)
	}
	if f.LegalCaseID != nil {
		q = q.WhereEq("legal_case_id", *f.LegalCaseID)
	}
	if f.WorkflowStatus != nil {
		q = q.WhereRaw(statusCondition(models.WorkflowStatus(*f.WorkflowStatus)))
	}

	return q.OrderBy("fatal_deadline").OrderBy("id").Limit(maxRows).Get(ctx)
}

// statusCondition matches the open deadlines in a status, reading a NULL column
// like Deadline.Workflow does.
func statusCondition(s models.WorkflowStatus) (string, any) {
	switch s {
	case models.WorkflowTriage:
		return "(workflow_status = ? OR (workflow_status IS NULL AND assignee_id IS NULL))", string(s)
	case models.WorkflowAssigned:
		return "(workflow_status = ? OR (workflow_status IS NULL AND assignee_id IS NOT NULL))", string(s)
	}

	return "workflow_status = ?", string(s)
}

// urgency classes a fatal date against today and the next business days.
func urgency(fatal, today, horizon date.Date) string {
	switch {
	case fatal.Before(today):
		return "overdue"
	case fatal == today:
		return "today"
	case !fatal.After(horizon):
		return "upcoming"
	}

	return "later"
}
