package publicationreviews

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// loaded is everything the page shows about one review.
type loaded struct {
	review   models.PublicationReview
	deadline models.Deadline
	kase     *models.LegalCase
	pub      models.Publication
}

// Show renders Erp/Law/PublicationReviews/Show: the deadline, the publication's
// current state, the case's open tasks and the decision form.
func Show(r *web.Request) *web.Response {
	l, err := load(r)
	if err != nil {
		return web.Fail(err)
	}
	page, err := showPage(r, l)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func load(r *web.Request) (loaded, error) {
	review, err := viewable(r)
	if err != nil {
		return loaded{}, err
	}
	deadline, err := deadlineOf(r, review)
	if err != nil {
		return loaded{}, err
	}
	kase, err := legalcase.FindVisible(r, deadline.LegalCaseID)
	if err != nil {
		return loaded{}, err
	}
	if err := legalcase.RecordView(r, kase, models.CurrentUser(r).ID, legalcase.SurfacePublicationReview); err != nil {
		return loaded{}, err
	}
	pub, err := model.Query[models.Publication]().WhereEq("id", review.PublicationID).WhereEq("firm_id", review.FirmID).First(r)

	return loaded{review: review, deadline: deadline, kase: kase, pub: pub}, err
}

func showPage(r *web.Request, l loaded) (pages.PublicationReviewShow, error) {
	correction, err := publications.CorrectionFor(r, &l.review, &l.deadline, &l.pub)
	if err != nil {
		return pages.PublicationReviewShow{}, err
	}
	tasks, err := openTasks(r, l.kase)
	if err != nil {
		return pages.PublicationReviewShow{}, err
	}
	text := legalcase.TextOf(l.kase)
	page := pages.PublicationReviewShow{
		Firm: *tenancy.CurrentFirm(r), Publication: publicationView(l.pub), Tasks: tasks, Correction: correction,
		LegalCase:            pages.ReviewCase{ID: l.kase.ID, Title: text.Title, CaseNumber: text.CaseNumber},
		SuggestedTriggerDate: suggestedDate(l, correction), CanDecide: auth.Authorize(r, policies.DecideReview(&l.review)) == nil,
	}

	return fillReviewViews(r, l, page)
}

func suggestedDate(l loaded, correction *publications.Correction) *date.Date {
	if correction != nil {
		return &correction.TriggerDate
	}

	return publications.SuggestedTrigger(&l.deadline, &l.pub)
}

func fillReviewViews(r *web.Request, l loaded, page pages.PublicationReviewShow) (pages.PublicationReviewShow, error) {
	var err error
	if page.Review, err = reviewView(r, l.review); err != nil {
		return page, err
	}
	page.Deadline, err = deadlineView(r, l.deadline)

	return page, err
}

func publicationView(p models.Publication) pages.ReviewPublication {
	return pages.ReviewPublication{
		ID: p.ID, Tribunal: p.Tribunal, AvailabilityDate: p.AvailabilityDate, PublicationDate: p.PublicationDate,
		Cancelled: p.IsCancelled(), CancelledOn: p.CancelledOn, CancellationReason: p.CancellationReason,
	}
}

func reviewView(ctx context.Context, rv models.PublicationReview) (pages.ReviewView, error) {
	by, err := userName(ctx, rv.DecidedByID)

	return pages.ReviewView{
		ID: rv.ID, Kind: rv.Kind, Status: rv.Status, FatalDeadlineBefore: rv.FatalDeadlineBefore, FatalDeadlineAfter: rv.FatalDeadlineAfter,
		TriggerDateAfter: rv.TriggerDateAfter, DecisionReason: rv.DecisionReason, DecidedByName: by, DecidedAt: rv.DecidedAt, FlaggedAt: rv.CreatedAt,
	}, err
}

func deadlineView(ctx context.Context, d models.Deadline) (pages.ReviewDeadline, error) {
	assignee, err := userName(ctx, d.AssigneeID)
	_, canRecalculate := deadlinecalc.RequestFor(&d)
	view := pages.ReviewDeadline{
		ID: d.ID, Title: d.Title, Kind: d.Kind, TriggerKind: d.TriggerKind, TriggerDate: d.TriggerDate, Length: d.Length, Unit: d.Unit,
		SoftDeadline: d.SoftDeadline, FatalDeadline: d.FatalDeadline, AssigneeName: assignee, IsOpen: d.IsOpen(),
		Completed: d.CompletedAt != nil, Cancelled: d.CancelledAt != nil, CanRecalculate: canRecalculate,
	}
	if d.Calculation != nil {
		view.Calculation = &d.Calculation.V
	}

	return view, err
}

func userName(ctx context.Context, id *int64) (*string, error) {
	if id == nil {
		return nil, nil
	}
	rows, err := model.Query[models.User]().WhereEq("id", *id).Limit(1).Get(ctx)
	if err != nil || len(rows) == 0 {
		return nil, err
	}

	return &rows[0].Name, nil
}

// openTasks are the case's open tasks, for the lawyer to check by hand.
func openTasks(ctx context.Context, c *models.LegalCase) ([]pages.ReviewTask, error) {
	rows, err := model.Query[models.Task]().WhereEq("firm_id", c.FirmID).WhereEq("legal_case_id", c.ID).
		WhereNull("completed_at").WhereRaw("status <> 'done'").OrderBy("due_on").OrderBy("id").Get(ctx)
	out := make([]pages.ReviewTask, 0, len(rows))
	for _, t := range rows {
		out = append(out, pages.ReviewTask{ID: t.ID, Title: t.Title, Status: string(t.Status), DueOn: t.DueOn})
	}

	return out, err
}
