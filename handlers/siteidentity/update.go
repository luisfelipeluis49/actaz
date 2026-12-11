package siteidentity

import (
	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/brphone"
	"github.com/luisfelipeluis49/actaz/support/sitesettings"
	"github.com/luisfelipeluis49/actaz/support/strictform"
)

// revocationEmail is the stricter shape of the revocation e-mail: no `#`, `?`,
// `%` or doubled dots, which the generic e-mail rule lets through.
const revocationEmail = `\A[A-Za-z0-9_+\-]+(?:\.[A-Za-z0-9_+\-]+)*@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)+\z`

var identityKeys = []string{
	"responsible_name", "registrations", "revocation_email", "revocation_phone", "transfer_mechanism",
	"transfer_destination_countries",
}

// IdentityForm is PATCH /adm/site-identity/{firm_id}. The assistant opt-in is
// not a field: only its own endpoint changes it. A partial request keeps the
// saved destination countries; sending them empty clears them.
type IdentityForm struct {
	ResponsibleName     string                        `json:"responsible_name"`
	Registrations       string                        `json:"registrations"`
	RevocationEmail     string                        `json:"revocation_email"`
	RevocationPhone     string                        `json:"revocation_phone"`
	TransferMechanism   string                        `json:"transfer_mechanism"`
	TransferDestination validation.Sometimes[*string] `json:"transfer_destination_countries"`
}

// Authorize sends guests to the login page before the form is validated.
func (IdentityForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules checks the lengths and the e-mail shape with the pt-BR messages.
func (f *IdentityForm) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.ResponsibleName, rule.Max(160).Message(sitesettings.MsgNameLength)),
		rule.Field(&f.Registrations, rule.Max(300).Message(sitesettings.MsgOABLength)),
		rule.Field(&f.RevocationEmail, rule.Email.Message(sitesettings.MsgEmail),
			rule.Regex(revocationEmail).Message(sitesettings.MsgEmail), rule.Max(254).Message(sitesettings.MsgEmail)),
		rule.Field(&f.RevocationPhone, rule.Max(30).Message(sitesettings.MsgPhone)),
		rule.Field(&f.TransferDestination, rule.Max(300).Message(sitesettings.MsgTransferLength)),
	)
}

// Update is PATCH /adm/site-identity/{firm_id}.
func Update(r *web.Request) *web.Response {
	firmID, denied := authorizeFirm(r, identityKeys...)
	if denied != nil {
		return denied
	}

	form, err := r.Validate[IdentityForm]()
	if err != nil {
		return web.Fail(err)
	}

	change, refusal := form.change()
	if refusal == nil {
		refusal, err = sitesettings.Save(r, firmID, models.CurrentUser(r).ID, change)
	}

	return respond(refusal, err, sitesettings.MsgSaved)
}

// authorizeFirm runs the checks every change of the identity starts with: the
// firm in the URL is the current one and the user administers it (404 before
// 403), then the body holds no key the form does not declare.
func authorizeFirm(r *web.Request, allowed ...string) (int64, *web.Response) {
	firmID, err := r.PathInt("firm_id")
	if err != nil {
		return 0, web.Abort(404)
	}

	if err := auth.Authorize(r, policies.ManageSiteIdentity(firmID)); err != nil {
		return 0, web.Fail(err)
	}

	if key := strictform.Unknown(r, allowed...); key != "" {
		return 0, web.Invalid(key, "Campo desconhecido.")
	}

	return firmID, nil
}

// change normalizes the form: blanks become nil, the phone and the OAB lines
// are parsed, and an unknown transfer mechanism is refused.
func (f IdentityForm) change() (sitesettings.Change, *sitesettings.Refusal) {
	registrations, refusal := sitesettings.ParseRegistrations(f.Registrations)
	if refusal != nil {
		return sitesettings.Change{}, refusal
	}

	change := sitesettings.Change{
		ResponsibleName: sitesettings.Blank(f.ResponsibleName), Registrations: registrations,
		RevocationEmail: sitesettings.Blank(f.RevocationEmail),
	}

	phone, refusal := normalizedPhone(f.RevocationPhone)
	if refusal != nil {
		return change, refusal
	}

	change.RevocationPhone = phone

	return f.withTransfer(change)
}

// normalizedPhone is the E.164 form of a Brazilian number, or a refusal.
func normalizedPhone(text string) (*string, *sitesettings.Refusal) {
	phone := sitesettings.Blank(text)
	if phone == nil {
		return nil, nil
	}

	normalized := brphone.Normalize(*phone)
	if normalized == "" {
		return nil, &sitesettings.Refusal{Field: "revocation_phone", Message: sitesettings.MsgPhone}
	}

	return &normalized, nil
}

func (f IdentityForm) withTransfer(change sitesettings.Change) (sitesettings.Change, *sitesettings.Refusal) {
	if mechanism := sitesettings.Blank(f.TransferMechanism); mechanism != nil {
		if *mechanism != models.TransferMechanismANPD {
			return change, &sitesettings.Refusal{Field: "transfer_mechanism", Message: sitesettings.MsgTransferMechanism}
		}

		change.TransferMechanism = mechanism
	}

	if value, sent := f.TransferDestination.Get(); sent {
		change.DestinationPresent = true

		if value != nil {
			change.TransferDestination = sitesettings.Blank(*value)
		}
	}

	return change, nil
}

// respond answers a refusal as a validation error, a failure as an error and
// success as a redirect back to the settings with the status message.
func respond(refusal *sitesettings.Refusal, err error, status string) *web.Response {
	switch {
	case err != nil:
		return web.Fail(err)
	case refusal != nil:
		return web.Invalid(refusal.Field, refusal.Message)
	}

	return web.Redirect(SettingsPath).With("status", status)
}
