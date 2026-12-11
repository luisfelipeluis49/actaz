package siteintake

import (
	"errors"
	"net/http"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/practiceareas"
	"github.com/luisfelipeluis49/actaz/support/siteintake"
)

// ThankYou is the flash message after a stored or discarded submission. A
// honeypot hit gets it too, so a bot learns nothing.
const ThankYou = "Recebemos sua mensagem. Em breve entraremos em contato."

// Contact is POST /contato.
func Contact(r *web.Request) *web.Response {
	form, err := r.Validate[ContactForm]()
	if err != nil {
		return web.Fail(err)
	}

	if isBot(form.Website) {
		return thanks()
	}

	return submit(r, siteintake.ChannelWebsiteForm, form.sender(r), siteintake.Payload{
		EntryPoint: "contact_form", PracticeArea: form.PracticeArea, Subject: "Contato pelo site", Description: form.Message,
		PrivacyAcknowledged: form.PrivacyAcknowledged, Consents: form.consents(), NeedsHumanReply: true,
	})
}

// Booking is POST /agendamento.
func Booking(r *web.Request) *web.Response {
	form, err := r.Validate[BookingForm]()
	if err != nil {
		return web.Fail(err)
	}

	if isBot(form.Website) {
		return thanks()
	}

	area, found := practiceareas.Find(form.Area)
	if !found {
		return web.Abort(http.StatusUnprocessableEntity)
	}

	return submit(r, siteintake.ChannelWebsiteForm, form.sender(r), form.payload(area))
}

// ChatbotLead is POST /chatbot/leads: the visitor chose the team over the bot.
func ChatbotLead(r *web.Request) *web.Response {
	form, err := r.Validate[ChatbotLeadForm]()
	if err != nil {
		return web.Fail(err)
	}

	return submit(r, siteintake.ChannelWebsiteChatbot, form.sender(r), siteintake.Payload{
		EntryPoint: "chatbot_lead", Subject: form.Subject, Description: form.Description,
		PrivacyAcknowledged: form.PrivacyAcknowledged, Consents: form.consents(), NeedsHumanReply: true,
	})
}

func thanks() *web.Response { return web.Back().With("status", ThankYou) }

// submit runs the checks the capture pipeline owns before any write (consent
// text version, then subject area) and hands the submission to the CRM.
func submit(r *web.Request, channel string, sender siteintake.Sender, payload siteintake.Payload) *web.Response {
	for _, invalid := range []*siteintake.FieldError{
		siteintake.ValidateConsents(payload.Consents), siteintake.ValidateArea(payload.PracticeArea),
	} {
		if invalid != nil {
			return web.Invalid(invalid.Field, invalid.Message)
		}
	}

	err := services.From(r).SiteCapturer.Capture(r, intakeFirm(r).ID, channel, sender, payload)
	if errors.Is(err, siteintake.ErrUnavailable) {
		return web.Abortf(http.StatusServiceUnavailable, "%s", siteintake.MsgUnavailable)
	}

	if err != nil {
		return web.Fail(err)
	}

	return thanks()
}

func (f *BookingForm) payload(area practiceareas.Area) siteintake.Payload {
	return siteintake.Payload{
		EntryPoint: "booking_form", PracticeArea: f.PracticeArea, Description: f.Message,
		Subject:             "Agendamento: " + area.Title + " em " + f.Date + " às " + f.Time,
		PrivacyAcknowledged: f.PrivacyAcknowledged, Consents: f.consents(), NeedsHumanReply: true,
	}
}

func (f *ContactForm) sender(r *web.Request) siteintake.Sender {
	return visitor(r, f.FirstName+" "+f.LastName, f.Email, f.Phone)
}

func (f *BookingForm) sender(r *web.Request) siteintake.Sender {
	return visitor(r, f.Name, f.Email, f.Phone)
}

func (f *ChatbotLeadForm) sender(r *web.Request) siteintake.Sender {
	return visitor(r, f.Name, f.Email, f.Phone)
}

// visitor carries the evidence kept with a consent: where and with what the
// submission came from. The e-mail and phone are never verified here.
func visitor(r *web.Request, name, email, phone string) siteintake.Sender {
	return siteintake.Sender{Name: name, Email: email, Phone: phone, IPAddress: r.IP(), UserAgent: r.Header.Get("User-Agent")}
}

func (c Consents) consents() siteintake.Consents {
	return siteintake.Consents{SensitiveData: c.ServiceSensitiveData, Newsletter: c.Newsletter, TextVersion: c.ConsentTextVersion}
}
