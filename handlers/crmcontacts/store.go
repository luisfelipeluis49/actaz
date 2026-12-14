package crmcontacts

import (
	"go.laravel.com/auth"
	"go.laravel.com/inertia"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const tooLong = "Use até :max caracteres."

// NewContact is the staff triage form. Sealed text and consents are accepted
// from a lawyer only; the handler drops them for anyone else.
type NewContact struct {
	PracticeArea       string `json:"practice_area"`
	Name               string `json:"name"`
	Email              string `json:"email"`
	Phone              string `json:"phone"`
	Subject            string `json:"subject"`
	Description        string `json:"description"`
	Channel            string `json:"channel"`
	SensitiveData      bool   `json:"service_sensitive_data"`
	Newsletter         bool   `json:"newsletter"`
	ConsentTextVersion string `json:"consent_text_version"`
}

// Authorize runs before validation: a guest goes to the login page and a
// member without the permission gets 403, never a 422 that hints at the form.
func (NewContact) Authorize(r *web.Request) error {
	if err := auth.Authenticated(r); err != nil {
		return err
	}

	return auth.Authorize(r, policies.ManageContacts())
}

// Rules are the pt-BR messages of the Rust form.
func (f *NewContact) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Name, rule.Required.Message("Informe o nome."), rule.Max(255).Message(tooLong)),
		rule.Field(&f.Email, rule.Email.Message("Informe um e-mail válido."), rule.Max(255).Message(tooLong)),
		rule.Field(&f.Phone, rule.Max(50).Message(tooLong)),
		rule.Field(&f.Subject, rule.Max(255).Message(tooLong)),
		rule.Field(&f.Description, rule.Max(5000).Message(tooLong)),
		rule.Field(&f.Channel, rule.In("telefone", "presencial").Message("Selecione telefone ou presencial.")),
		rule.Field(&f.ConsentTextVersion, rule.Max(32)),
	)
}

// Create renders Erp/Crm/Triage.
func Create(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageContacts()); err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, pages.Triage{Firm: *tenancy.CurrentFirm(r), LegalTriage: policies.CanPerformLegalTriage(r)}).
		WithHeader("Cache-Control", "private, no-store")
}

// Store opens a lead through the manual channel and goes back to the list.
func Store(r *web.Request) *web.Response {
	form, err := r.Validate[NewContact]()
	if err != nil {
		return web.Fail(err)
	}

	legal := policies.CanPerformLegalTriage(r)
	consents := crmcapture.Consents{SensitiveData: legal && form.SensitiveData, Newsletter: legal && form.Newsletter, TextVersion: form.ConsentTextVersion}
	if err := checkConsentFields(form, consents); err != nil {
		return web.Fail(err)
	}

	if _, err := crmcapture.Capture(r, tenancy.FirmID(r), crmcapture.Manual, sender(form), payload(r, form, legal, consents)); err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/contacts")
}

func sender(form NewContact) crmcapture.Sender {
	return crmcapture.Sender{Name: form.Name, Email: form.Email, EmailVerified: true, Phone: form.Phone, PhoneVerified: true}
}

func payload(r *web.Request, form NewContact, legal bool, consents crmcapture.Consents) crmcapture.Payload {
	channel := form.Channel
	if channel == "" {
		channel = "staff"
	}

	data := crmcapture.Payload{
		EntryPoint: "staff_triage", PracticeArea: form.PracticeArea, ConsentChannel: channel,
		ActorUserID: &models.CurrentUser(r).ID, Consents: consents,
	}
	if legal {
		data.Subject, data.Description = form.Subject, form.Description
	}

	return data
}
