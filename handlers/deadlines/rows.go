package deadlines

import (
	"context"
	"slices"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// horizons caches, per court, the last day of the "upcoming" window.
type horizons struct {
	ctx     context.Context
	firmID  int64
	today   date.Date
	byCourt map[string]date.Date
}

func newHorizons(ctx context.Context, today date.Date) *horizons {
	return &horizons{ctx: ctx, firmID: tenancy.FirmID(ctx), today: today, byCourt: map[string]date.Date{}}
}

// of is the date `upcomingBusinessDays` business days after today for the
// deadline's court; today itself when the calendar cannot say.
func (h *horizons) of(d models.Deadline) (date.Date, error) {
	key := ""
	if d.CourtRef != nil {
		key = *d.CourtRef
	}
	if known, ok := h.byCourt[key]; ok {
		return known, nil
	}
	horizon, err := h.compute(key)
	h.byCourt[key] = horizon

	return horizon, err
}

func (h *horizons) compute(key string) (date.Date, error) {
	court, _ := courtref.Parse(key)
	calendar, err := models.LoadCourtCalendar(h.ctx, h.firmID, court, h.today)
	if err != nil {
		return h.today, err
	}
	horizon, err := deadlines.AddBusinessDays(calendar, court, h.today, upcomingBusinessDays)
	if err != nil {
		return h.today, nil //nolint:nilerr // the list falls back to today when the walk fails
	}

	return horizon, nil
}

func listRows(ctx context.Context, rows []models.Deadline, cases []pages.DeadlineCase, members []team.MemberOption, today date.Date) ([]pages.DeadlineListRow, error) {
	horizon := newHorizons(ctx, today)
	list := make([]pages.DeadlineListRow, 0, len(rows))
	for _, d := range rows {
		limit, err := horizon.of(d)
		if err != nil {
			return nil, err
		}
		list = append(list, listRow(d, caseOf(cases, d.LegalCaseID), members, urgency(d.FatalDeadline, today, limit)))
	}

	return list, nil
}

func listRow(d models.Deadline, c pages.DeadlineCase, members []team.MemberOption, urgency string) pages.DeadlineListRow {
	row := pages.DeadlineListRow{
		ID: d.ID, Title: d.Title, Kind: d.Kind, LegalCaseID: d.LegalCaseID, CaseTitle: c.Title, CaseNumber: c.CaseNumber,
		AssigneeName: nameOf(members, d.AssigneeID), SoftDeadline: d.SoftDeadline, FatalDeadline: d.FatalDeadline,
		Urgency: urgency, WorkflowStatus: d.Workflow(),
	}
	if d.Calculation != nil {
		row.Calculation = &d.Calculation.V
	}

	return row
}

func caseOf(cases []pages.DeadlineCase, id int64) pages.DeadlineCase {
	i := slices.IndexFunc(cases, func(c pages.DeadlineCase) bool { return c.ID == id })
	if i < 0 {
		return pages.DeadlineCase{}
	}

	return cases[i]
}

func nameOf(members []team.MemberOption, id *int64) *string {
	if id == nil {
		return nil
	}
	i := slices.IndexFunc(members, func(m team.MemberOption) bool { return m.ID == *id })
	if i < 0 {
		return nil
	}

	return &members[i].Name
}

// reviewRows are the firm's pending recalculation proposals (#25).
func reviewRows(ctx context.Context, cases []pages.DeadlineCase) ([]pages.ReviewRow, error) {
	pending, err := deadlinecalc.PendingReviews(ctx, tenancy.FirmID(ctx))
	if err != nil {
		return nil, err
	}
	rows := make([]pages.ReviewRow, 0, len(pending))
	for _, review := range pending {
		d, found, err := deadlinecalc.DeadlineOf(ctx, review)
		if err != nil {
			return nil, err
		}
		if found {
			rows = append(rows, reviewRow(review, d, caseOf(cases, d.LegalCaseID)))
		}
	}

	return rows, nil
}

func reviewRow(review models.DeadlineReview, d models.Deadline, c pages.DeadlineCase) pages.ReviewRow {
	label := c.Title
	if c.CaseNumber != nil {
		label = *c.CaseNumber
	}

	return pages.ReviewRow{
		ID: review.ID, DeadlineID: d.ID, DeadlineTitle: d.Title, CaseLabel: label,
		PreviousFatalDeadline: review.PreviousFatalDeadline, ProposedFatalDeadline: review.ProposedFatalDeadline,
		PreviousSoftDeadline: review.PreviousSoftDeadline, ProposedSoftDeadline: review.ProposedSoftDeadline,
		Reason: review.Reason, Calculation: &review.ProposedCalculation.V,
	}
}
