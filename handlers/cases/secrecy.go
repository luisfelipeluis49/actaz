package cases

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/agenda"
)

// LiftInput records the court decision that lifted a sealed case's secrecy.
type LiftInput struct {
	LiftedOn *date.Date `json:"lifted_on"`
	Decision string     `json:"decision"`
}

// Authorize sends guests to the login page before the form is validated.
func (LiftInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules holds the pt-BR messages of the Rust form.
func (f *LiftInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.LiftedOn, rule.Required.Message("Informe a data da decisão que levantou o sigilo.")).Invalid("Informe uma data válida."),
		rule.Field(&f.Decision, rule.Required.Message("Informe a decisão que levantou o sigilo."), rule.Max(2000).Message(tooLong)),
	)
}

// ReleaseInput is the confirmation of the release.
type ReleaseInput struct {
	Confirm bool `json:"confirm"`
}

// Authorize sends guests to the login page before the form is validated.
func (ReleaseInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the explicit confirmation.
func (f *ReleaseInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Confirm, rule.Accepted.Message("Confirme que deseja liberar este processo para todo o escritório.")),
	)
}

// LiftedMeta is what the lifting logs: the date only, the decision stays sealed.
type LiftedMeta struct {
	LiftedOn string `json:"lifted_on"`
}

// liftable is a sealed case whose secrecy the member may lift.
func liftable(r *web.Request) (*models.LegalCase, error) {
	row, err := sealedCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.LiftSecrecy(row))
	}

	return row, err
}

// LiftSecrecy records the date and the decision. The case stays sealed: nobody
// outside the allow-list sees it until it is released.
func LiftSecrecy(r *web.Request) *web.Response {
	row, err := liftable(r)
	var in LiftInput
	if err == nil {
		in, err = r.Validate[LiftInput]()
	}
	if err != nil {
		return web.Fail(err)
	}
	if in.LiftedOn.After(agenda.Today(r)) {
		return web.Invalid("lifted_on", "A data da decisão não pode ser futura.")
	}
	if err := recordLifting(r, row, in); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", "Levantamento do sigilo registrado. O processo continua restrito até ser liberado para o escritório.")
}

func recordLifting(r *web.Request, row *models.LegalCase, in LiftInput) error {
	actor := models.CurrentUser(r).ID
	values := db.Values{"secrecy_lifted_on": *in.LiftedOn, "secrecy_lifted_by_user_id": actor, "secrecy_lift_decision": in.Decision}

	return db.Transaction(r, func(ctx context.Context) error {
		if err := model.Update(ctx, row, values); err != nil {
			return err
		}

		return record(ctx, row, actor, "legal_case.secrecy_lifted", LiftedMeta{LiftedOn: in.LiftedOn.String()})
	})
}
