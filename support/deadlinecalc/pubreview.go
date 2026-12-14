package deadlinecalc

import (
	"context"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// A publication review is a deadline flagged by the import because its source
// publication was cancelled or changed (#91, ADR 0016). The import only flags;
// a lawyer decides, and a fatal date is never changed without that decision.

// ReviewDecision is what the lawyer decided, with the inputs it needs.
type ReviewDecision struct {
	Kind string
	// TriggerDate and Confirmed are required to recalculate: the trigger date
	// the lawyer confirms and the fatal date the preview showed.
	TriggerDate, Confirmed *date.Date
	// Reason is required to cancel.
	Reason *string
}

// DecideReview applies the decision inside a locked transaction and logs it
// (ids and dates only: sealed cases, #28).
func DecideReview(ctx context.Context, review *models.PublicationReview, actorID int64, in ReviewDecision) error {
	return db.Transaction(ctx, func(ctx context.Context) error {
		locked, err := lockReview(ctx, review.FirmID, review.ID)
		if err != nil {
			return err
		}
		*review = locked
		if !review.IsPending() {
			return invalid("decision", "Esta revisão já foi decidida.")
		}

		return applyDecision(ctx, review, actorID, in)
	})
}

func lockReview(ctx context.Context, firmID, id int64) (models.PublicationReview, error) {
	return model.Query[models.PublicationReview]().WhereEq("firm_id", firmID).WhereEq("id", id).LockForUpdate().First(ctx)
}

func applyDecision(ctx context.Context, review *models.PublicationReview, actorID int64, in ReviewDecision) error {
	reason := trimmed(in.Reason)
	switch in.Kind {
	case models.DecisionKeep:
		return keepReview(ctx, review, actorID, reason)
	case models.DecisionRecalculate:
		return recalculateReview(ctx, review, actorID, in, reason)
	case models.DecisionCancel:
		return cancelReview(ctx, review, actorID, reason)
	}

	return invalid("decision", "Escolha uma decisão.")
}

func trimmed(s *string) *string {
	if s == nil {
		return nil
	}
	if t := strings.TrimSpace(*s); t != "" {
		return &t
	}

	return nil
}

func keepReview(ctx context.Context, review *models.PublicationReview, actorID int64, reason *string) error {
	d, err := reviewDeadline(ctx, review)
	if err != nil {
		return err
	}
	if err := resolveReview(ctx, review, models.PubReviewKept, actorID, reason, nil, nil); err != nil {
		return err
	}

	return logDeadline(ctx, &d, &actorID, "deadline.publication_review_kept", reviewMeta(review, &d))
}

func reviewMeta(review *models.PublicationReview, d *models.Deadline) map[string]any {
	return map[string]any{
		"review_id": review.ID, "publication_id": review.PublicationID, "kind": review.Kind, "fatal_deadline": d.FatalDeadline,
	}
}

func recalculateReview(ctx context.Context, review *models.PublicationReview, actorID int64, in ReviewDecision, reason *string) error {
	if err := checkRecalculationInput(in); err != nil {
		return err
	}
	d, err := openReviewDeadline(ctx, review)
	if err != nil {
		return err
	}
	calc, req, err := recalculated(ctx, &d, *in.TriggerDate)
	if err != nil {
		return err
	}
	if calc.FatalDate != *in.Confirmed {
		return invalid("trigger_date", "O cálculo mudou desde a pré-visualização. Confira o novo prazo fatal e confirme novamente.")
	}

	return applyRecalculation(ctx, review, &d, actorID, recalculation{calc: calc, req: req, reason: reason})
}

func checkRecalculationInput(in ReviewDecision) error {
	if in.TriggerDate == nil {
		return invalid("trigger_date", "Informe a data do marco inicial.")
	}
	if in.Confirmed == nil {
		return invalid("trigger_date", "Confira o novo prazo fatal calculado antes de salvar.")
	}

	return nil
}

// recalculated re-runs the engine with the deadline's stored rule and the
// confirmed trigger date.
func recalculated(ctx context.Context, d *models.Deadline, trigger date.Date) (deadlines.Calculation, deadlines.Request, error) {
	req, ok := RequestFor(d)
	if !ok {
		return deadlines.Calculation{}, req, invalid("decision", "Este prazo foi cadastrado sem os dados do cálculo; mantenha-o ou cancele-o e cadastre um novo.")
	}
	req.TriggerDate = trigger
	calc, err := CalculateOrInvalid(ctx, d.FirmID, req)

	return calc, req, err
}

type recalculation struct {
	calc   deadlines.Calculation
	req    deadlines.Request
	reason *string
}

func applyRecalculation(ctx context.Context, review *models.PublicationReview, d *models.Deadline, actorID int64, rc recalculation) error {
	previous, trigger := d.FatalDeadline, rc.req.TriggerDate
	if err := model.Update(ctx, d, recalculatedValues(d, rc)); err != nil {
		return err
	}
	// A pending #25 proposal was computed from the old trigger date, so it no
	// longer applies.
	if err := SupersedePending(ctx, d.ID); err != nil {
		return err
	}
	if err := resolveReview(ctx, review, models.PubReviewRecalculated, actorID, rc.reason, &rc.calc.FatalDate, &trigger); err != nil {
		return err
	}
	meta := reviewMeta(review, d)
	meta["trigger_date"], meta["previous_fatal_deadline"] = trigger, previous
	meta["soft_deadline"], meta["rule_version"] = d.SoftDeadline, rc.calc.RuleVersion

	return logDeadline(ctx, d, &actorID, "deadline.publication_review_recalculated", meta)
}

func recalculatedValues(d *models.Deadline, rc recalculation) db.Values {
	availability := d.AvailabilityDate
	if rc.req.TriggerKind == deadlines.Availability {
		availability = &rc.req.TriggerDate
	}

	return db.Values{
		"trigger_date": rc.req.TriggerDate, "availability_date": availability, "publication_date": rc.calc.PublicationDate,
		"soft_deadline": rc.calc.SoftDate, "fatal_deadline": rc.calc.FatalDate, "calculation": db.JSON[deadlines.Calculation]{V: rc.calc},
	}
}

// cancelReview closes the deadline and resolves the review. The reason is free
// text that may describe a sealed case, so only ids and dates are logged (#28).
func cancelReview(ctx context.Context, review *models.PublicationReview, actorID int64, reason *string) error {
	if reason == nil {
		return invalid("reason", "Informe o motivo do cancelamento do prazo.")
	}
	d, err := openReviewDeadline(ctx, review)
	if err != nil {
		return err
	}
	if err := markDeadlineCancelled(ctx, &d, actorID, *reason); err != nil {
		return err
	}
	if err := resolveReview(ctx, review, models.PubReviewCancelled, actorID, reason, nil, nil); err != nil {
		return err
	}
	meta := reviewMeta(review, &d)
	meta["legal_case_id"] = d.LegalCaseID

	return logDeadline(ctx, &d, &actorID, "deadline.cancelled", meta)
}

func markDeadlineCancelled(ctx context.Context, d *models.Deadline, actorID int64, reason string) error {
	err := model.Update(ctx, d, db.Values{"cancelled_at": time.Now().UTC(), "cancelled_by_id": actorID, "cancellation_reason": reason})
	if err != nil {
		return err
	}

	return SupersedePending(ctx, d.ID)
}

// reviewDeadline is the flagged deadline, scoped to the review's firm and locked.
func reviewDeadline(ctx context.Context, review *models.PublicationReview) (models.Deadline, error) {
	return model.Query[models.Deadline]().WhereEq("id", review.DeadlineID).WhereEq("firm_id", review.FirmID).LockForUpdate().First(ctx)
}

// openReviewDeadline is the deadline if still open: recalculating or cancelling
// one closed in the meantime is refused.
func openReviewDeadline(ctx context.Context, review *models.PublicationReview) (models.Deadline, error) {
	d, err := reviewDeadline(ctx, review)
	if err != nil {
		return d, err
	}
	if !d.IsOpen() {
		return d, invalid("decision", "O prazo já foi encerrado; só é possível mantê-lo como está.")
	}

	return d, nil
}

func resolveReview(ctx context.Context, review *models.PublicationReview, status string, actorID int64, reason *string, fatalAfter, triggerAfter *date.Date) error {
	return model.Update(ctx, review, db.Values{
		"status": status, "decision_reason": reason, "fatal_deadline_after": fatalAfter, "trigger_date_after": triggerAfter,
		"decided_by_id": actorID, "decided_at": time.Now().UTC(),
	})
}
