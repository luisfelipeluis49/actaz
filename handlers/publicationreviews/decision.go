package publicationreviews

import (
	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
)

// DecisionInput is the lawyer's decision on a flagged deadline.
type DecisionInput struct {
	Decision    string     `json:"decision"`
	TriggerDate *date.Date `json:"trigger_date"`
	// ConfirmedFatalDeadline is the fatal date shown in the preview; the server
	// recomputes it and refuses a mismatch.
	ConfirmedFatalDeadline *date.Date `json:"confirmed_fatal_deadline"`
	Reason                 *string    `json:"reason"`
}

// Authorize lets any member with the view permission get validation feedback.
func (DecisionInput) Authorize(r *web.Request) error { return auth.Authorize(r, policies.ViewReview()) }

// Rules holds the pt-BR messages of the Rust form.
func (f *DecisionInput) Rules() validation.Rules {
	choose := "Escolha uma decisão."

	return validation.For(f,
		rule.Field(&f.Decision, rule.Required.Message(choose),
			rule.In(models.DecisionKeep, models.DecisionRecalculate, models.DecisionCancel).Message(choose)),
		rule.Field(&f.Reason, rule.Max(1000).Message("Use no máximo :max caracteres.")),
	)
}

// Store keeps, recalculates or cancels the flagged deadline. Other firms'
// reviews and sealed cases outside the user's allow-list are 404; a decided
// review cannot be decided again.
func Store(r *web.Request) *web.Response {
	review, err := viewable(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[DecisionInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := decide(r, &review, in); err != nil {
		return web.Fail(err)
	}

	return web.Redirect(showPath(review.ID)).With("status", messages[in.Decision])
}

var messages = map[string]string{
	models.DecisionKeep:        "Prazo mantido sem alterações.",
	models.DecisionRecalculate: "Prazo recalculado com a nova data do marco inicial.",
	models.DecisionCancel:      "Prazo cancelado.",
}

func decide(r *web.Request, review *models.PublicationReview, in DecisionInput) error {
	if !review.IsPending() {
		return deadlinecalc.Invalid("decision", "Esta revisão já foi decidida.")
	}
	if err := auth.Authorize(r, policies.DecideReview(review)); err != nil {
		return err
	}

	return deadlinecalc.DecideReview(r, review, models.CurrentUser(r).ID, deadlinecalc.ReviewDecision{
		Kind: in.Decision, TriggerDate: in.TriggerDate, Confirmed: in.ConfirmedFatalDeadline, Reason: in.Reason,
	})
}
