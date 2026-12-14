package publications

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// visibleDeadlines scopes a review query to the deadlines of cases the viewer
// may see (sealed cases, #28).
func visibleDeadlines(ctx context.Context, q *model.Builder[models.PublicationReview]) (*model.Builder[models.PublicationReview], error) {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return nil, err
	}
	sql, args := viewer.VisibleCaseIDs(ctx)

	return q.WhereEq("firm_id", viewer.FirmID).WhereRaw(
		"deadline_id IN (SELECT id FROM deadlines WHERE firm_id = ? AND legal_case_id IN ("+sql+"))", append([]any{viewer.FirmID}, args...)...), nil
}

// FindReview is the firm's review if its deadline's case is visible to the
// viewer, otherwise a 404 (db.NotFoundError).
func FindReview(ctx context.Context, id int64) (models.PublicationReview, error) {
	q, err := visibleDeadlines(ctx, model.Query[models.PublicationReview]().WhereEq("id", id))
	if err != nil {
		return models.PublicationReview{}, err
	}

	return q.First(ctx)
}

// PendingReviews are the pending reviews of deadlines on cases the viewer may
// see, oldest fatal date first.
func PendingReviews(ctx context.Context) ([]models.PublicationReview, error) {
	q, err := visibleDeadlines(ctx, model.Query[models.PublicationReview]().WhereEq("status", models.PubReviewPending))
	if err != nil {
		return nil, err
	}

	return q.OrderBy("fatal_deadline_before").OrderBy("id").Get(ctx)
}

// Correction is the #107 / #81 round 2 G5 card for a corrected communication:
// the original (earlier) fatal date stays active, and the date counted from the
// correction is shown for the lawyer to choose. Nothing is saved until the
// lawyer decides.
type Correction struct {
	// TriggerDate is the publication's new availability date when DJEN changed
	// it; otherwise the São Paulo date ActaZ first saw the corrected content.
	TriggerDate         date.Date              `json:"trigger_date"`
	FromNewAvailability bool                   `json:"from_new_availability"`
	FatalDeadline       *date.Date             `json:"fatal_deadline"`
	Calculation         *deadlines.Calculation `json:"calculation"`
	Error               *string                `json:"error"`
}

// CorrectionFor computes the correction card, or nil when it does not apply:
// only a pending change of a deadline still open and counted from the DJEN
// availability date moves with the communication.
func CorrectionFor(ctx context.Context, review *models.PublicationReview, d *models.Deadline, p *models.Publication) (*Correction, error) {
	if !offersCorrection(review, d, p) {
		return nil, nil
	}
	req, ok := deadlinecalc.RequestFor(d)
	if !ok {
		return nil, nil
	}
	fromNew, trigger := correctionTrigger(review, d, p)
	req.TriggerDate = trigger

	return correctionOf(ctx, d.FirmID, req, fromNew)
}

func offersCorrection(review *models.PublicationReview, d *models.Deadline, p *models.Publication) bool {
	return review.Kind == models.ReviewKindChanged && review.IsPending() && !p.IsCancelled() && d.IsOpen() &&
		d.TriggerKind != nil && *d.TriggerKind == deadlines.Availability
}

func correctionTrigger(review *models.PublicationReview, d *models.Deadline, p *models.Publication) (bool, date.Date) {
	original := d.AvailabilityDate
	if original == nil {
		original = d.TriggerDate
	}
	if original != nil && p.AvailabilityDate.After(*original) {
		return true, p.AvailabilityDate
	}

	return false, date.Of(review.CreatedAt.In(zone.Location))
}

func correctionOf(ctx context.Context, firmID int64, req deadlines.Request, fromNew bool) (*Correction, error) {
	out := &Correction{TriggerDate: req.TriggerDate, FromNewAvailability: fromNew}
	calendar, err := deadlinecalc.CalendarFor(ctx, firmID, req)
	if err != nil {
		return nil, err
	}
	calc, err := calendar.Calculate(req)
	if err != nil {
		message := err.Error()
		out.Error = &message

		return out, nil
	}
	out.FatalDeadline, out.Calculation = &calc.FatalDate, &calc

	return out, nil
}

// SuggestedTrigger is the trigger date offered for a recalculation: the
// publication's (new) availability date when the deadline counts from
// availability, otherwise the deadline's own. The lawyer always confirms it.
func SuggestedTrigger(d *models.Deadline, p *models.Publication) *date.Date {
	if d.TriggerKind != nil && *d.TriggerKind == deadlines.Availability && !p.IsCancelled() {
		return &p.AvailabilityDate
	}

	return d.TriggerDate
}

// PreviewRecalculation is the engine's answer for a recalculation: the
// deadline's stored rule with the trigger date being confirmed. Read-only; the
// decision recomputes and refuses to save a date the lawyer did not see.
func PreviewRecalculation(ctx context.Context, d *models.Deadline, trigger date.Date) (map[string]any, error) {
	req, ok := deadlinecalc.RequestFor(d)
	if !ok {
		return map[string]any{"ready": true, "error": "Este prazo foi cadastrado sem os dados do cálculo."}, nil
	}
	req.TriggerDate = trigger
	// Loaded from the request, so a portal trigger (#103, F3) or a backward
	// deadline (#103, F4) gets its days too.
	calendar, err := deadlinecalc.CalendarFor(ctx, d.FirmID, req)
	if err != nil {
		return nil, err
	}
	calc, err := calendar.Calculate(req)
	if err != nil {
		return map[string]any{"ready": true, "error": err.Error()}, nil
	}

	return map[string]any{"ready": true, "calculation": calc}, nil
}

// PendingByDeadline maps the firm's deadline ids to their pending review, for
// warnings on lists the caller already scoped to visible cases.
func PendingByDeadline(ctx context.Context, firmID int64) (map[int64]int64, error) {
	rows, err := model.Query[models.PublicationReview]().WhereEq("firm_id", firmID).WhereEq("status", models.PubReviewPending).Get(ctx)
	out := make(map[int64]int64, len(rows))
	for _, r := range rows {
		out[r.DeadlineID] = r.ID
	}

	return out, err
}
