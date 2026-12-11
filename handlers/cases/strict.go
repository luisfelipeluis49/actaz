package cases

import (
	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
)

// StrictInput turns strict secrecy on (true) or off (false).
type StrictInput struct {
	Strict bool `json:"strict"`
}

// Authorize sends guests to the login page before the form is validated.
func (StrictInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// SetStrict switches a sealed case's strict secrecy (#99, ADR 0017): only its
// allow-list sees it, partners included. Only someone on the allow-list may.
func SetStrict(r *web.Request) *web.Response {
	row, err := sealedCase(r)
	if err == nil {
		err = auth.Authorize(r, policies.ManageStrictSeal(row))
	}
	var in StrictInput
	if err == nil {
		in, err = r.Validate[StrictInput]()
	}
	if err != nil {
		return web.Fail(err)
	}
	if row.StrictSeal == in.Strict {
		return web.Back()
	}

	return switched(r, row, in.Strict)
}

func switched(r *web.Request, row *models.LegalCase, strict bool) *web.Response {
	if err := toggle(r, row, strict); err != nil {
		return web.Fail(err)
	}

	return web.Back().With("status", strictStatus(strict))
}

func toggle(r *web.Request, row *models.LegalCase, strict bool) error {
	if err := model.Update(r, row, db.Values{"strict_seal": strict}); err != nil {
		return err
	}
	action := "legal_case.strict_seal_disabled"
	if strict {
		action = "legal_case.strict_seal_enabled"
	}

	return record(r, row, models.CurrentUser(r).ID, action, struct{}{})
}

func strictStatus(strict bool) string {
	if strict {
		return "Sigilo estrito ativado: só os membros autorizados veem este processo."
	}

	return "Sigilo estrito desativado."
}
