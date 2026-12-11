package siteidentity

import (
	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/sitesettings"
)

// AssistantForm is POST /adm/site-identity/{firm_id}/website-assistant:
// "enable" or "disable", plus the transfer revision the page showed.
type AssistantForm struct {
	Action                   string  `json:"action"`
	TransferSettingsRevision *uint64 `json:"transfer_settings_revision"`
}

// Authorize sends guests to the login page before the form is validated.
func (AssistantForm) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules requires the action.
func (f *AssistantForm) Rules() validation.Rules {
	return validation.For(f, rule.Field(&f.Action, rule.Required.Message(sitesettings.MsgAssistantAction)))
}

// WebsiteAssistant is the only way the assistant opt-in changes.
func WebsiteAssistant(r *web.Request) *web.Response {
	firmID, denied := authorizeFirm(r, "action", "transfer_settings_revision")
	if denied != nil {
		return denied
	}

	form, err := r.Validate[AssistantForm]()
	if err != nil {
		return web.Fail(err)
	}

	if form.Action != "enable" && form.Action != "disable" {
		return web.Invalid("action", sitesettings.MsgAssistantAction)
	}

	userID, enable := models.CurrentUser(r).ID, form.Action == "enable"
	refusal, err := sitesettings.SetAssistant(r, firmID, userID, enable, form.TransferSettingsRevision)

	return respond(refusal, err, sitesettings.MsgSaved)
}
