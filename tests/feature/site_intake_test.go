package feature_test

import (
	"net/http"
	"net/url"
	"testing"

	"github.com/luisfelipeluis49/actaz/support/siteintake"
	"github.com/luisfelipeluis49/actaz/tests"
)

// The capture pipeline (contacts, consent evidence, duplicate matching) is the
// CRM module's: until it registers itself, these tests assert what the SITE
// module hands over (tests.RecordCaptures) and skip the stored-row checks.
const crmCapture = "persisted contacts and consent rows belong to the CRM channel_capture port (docs/migration/site-gaps.md)"

// publishedSite is a firm with a complete identity, the URL prefix that routes
// to it, and the recorder of what the intake hands to the CRM.
func publishedSite(t *testing.T) (*tests.Firm, string, *tests.Captures) {
	t.Helper()

	firm := tests.NewFirm(t)
	captures := tests.RecordCaptures(t, firm.Client)

	return firm, firm.PublishedSite(), captures
}

func TestContactFormHandsOverThePrecontractBasisAndSeparateConsent(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)

	firm.Client.From(site+"/contato").WithIP("192.0.2.7").WithHeader("User-Agent", "ActaZ test browser").
		Post(site+"/contato", url.Values{
			"first_name": {"Joana"}, "last_name": {"Prado"}, "phone": {"(11) 91234-5678"},
			"email": {"joana@exemplo.com.br"}, "message": {"Preciso revisar um contrato."},
			"service_sensitive_data": {"1"}, "consent_text_version": {"2026-12-04.v1"}, "privacy_acknowledged": {"1"},
		}).AssertRedirectBackWithoutErrors()

	call := captures.One(t)
	if call.FirmID != firm.Model.ID || call.Channel != siteintake.ChannelWebsiteForm || call.Sender.Name != "Joana Prado" {
		t.Fatalf("unexpected capture: %+v", call)
	}

	assertConsentEvidence(t, call)
	t.Skip(crmCapture + ": contacts.legal_basis lgpd_7_v, consent text hash, no newsletter row")
}

// assertConsentEvidence checks what a consent record is built from: where the
// visitor came from and that each purpose was opted into on its own.
func assertConsentEvidence(t *testing.T, call tests.Capture) {
	t.Helper()

	if call.Sender.IPAddress != "192.0.2.7" || call.Sender.UserAgent != "ActaZ test browser" {
		t.Fatalf("the consent evidence lost its origin: %+v", call.Sender)
	}

	if !call.Payload.PrivacyAcknowledged || !call.Payload.Consents.SensitiveData || call.Payload.Consents.Newsletter {
		t.Fatalf("consents must stay specific to each purpose: %+v", call.Payload.Consents)
	}
}

func TestContactFormRequiresPrivacyAcknowledgment(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)

	firm.Client.From(site+"/contato").Post(site+"/contato", url.Values{
		"first_name": {"Joana"}, "last_name": {"Prado"}, "phone": {"(11) 91234-5678"}, "email": {"joana@exemplo.com.br"},
	}).AssertRedirectBackWithErrors("privacy_acknowledged")

	captures.AssertNone(t)
}

func TestPublicIntakeRejectsOptInUnderAnUnknownTextVersion(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)

	firm.Client.PostJSON(site+"/contato", map[string]any{
		"first_name": "Joana", "last_name": "Prado", "email": "joana@example.com", "phone": "11912345678",
		"privacy_acknowledged": true, "newsletter": true, "consent_text_version": "obsolete",
	}).AssertStatus(422).AssertInvalidMessage("consent_text_version", "Atualize a página")

	captures.AssertNone(t)
}

func TestPublicIntakeValidatesTheSubjectArea(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)
	forms := map[string]map[string]any{
		"/contato":     {"first_name": "Joana", "last_name": "Prado"},
		"/agendamento": {"name": "Joana Prado", "area": "direito-do-trabalho", "date": "2027-01-15", "time": "10:00"},
	}

	for path, data := range forms {
		data["email"], data["phone"], data["privacy_acknowledged"] = "joana@example.test", "11912345678", true
		data["practice_area"] = "not_a_practice_area"

		firm.Client.PostJSON(site+path, data).AssertStatus(422).
			AssertInvalidMessage("practice_area", "Selecione uma área do assunto válida.")
	}

	captures.AssertNone(t)
}

func TestHoneypotSubmissionsAreDiscarded(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)

	firm.Client.From(site+"/contato").Post(site+"/contato", url.Values{
		"first_name": {"Bot"}, "last_name": {"Spam"}, "phone": {"000"}, "email": {"bot@spam.example"},
		"privacy_acknowledged": {"1"}, "website": {"https://spam.example"},
	}).AssertRedirectBackWithoutErrors()

	captures.AssertNone(t)
}

func book(firm *tests.Firm, site string) {
	firm.Client.From(site+"/agendamento").Post(site+"/agendamento", url.Values{
		"name": {"Carlos Lima"}, "email": {"carlos@exemplo.com.br"}, "phone": {"(11) 99999-0000"},
		"area": {"direito-do-trabalho"}, "date": {"2027-01-16"}, "time": {"11:30"},
		"message": {"Gostaria de discutir meu contrato."}, "privacy_acknowledged": {"1"},
	}).AssertRedirectBackWithoutErrors()
}

func TestBookingFormHandsOverAreaDateAndTime(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)

	book(firm, site)

	payload := captures.One(t).Payload
	if payload.EntryPoint != "booking_form" || payload.Description != "Gostaria de discutir meu contrato." {
		t.Fatalf("unexpected payload: %+v", payload)
	}

	if want := "Agendamento: Direito do Trabalho em 2027-01-16 às 11:30"; payload.Subject != want {
		t.Fatalf("subject = %q, want %q", payload.Subject, want)
	}

	t.Skip(crmCapture + ": contacts.source website_form, channel_capture_entries.potential_duplicate on the second booking")
}

func sendLead(firm *tests.Firm, site string) {
	firm.Client.From(site+"/").Post(site+"/chatbot/leads", url.Values{
		"name": {"Marina Alves"}, "email": {"marina@example.com"}, "subject": {"Dúvida sobre contrato"},
		"description": {"Gostaria de conversar com a equipe."}, "privacy_acknowledged": {"1"},
	}).AssertRedirectBackWithoutErrors()
}

func TestChatbotLeadIsHandedOverWithAcknowledgmentAndChatbotChannel(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)

	sendLead(firm, site)

	call := captures.One(t)
	if call.Channel != siteintake.ChannelWebsiteChatbot || call.Sender.Phone != "" || !call.Payload.PrivacyAcknowledged {
		t.Fatalf("unexpected lead: %+v", call)
	}

	if call.Payload.Description != "Gostaria de conversar com a equipe." {
		t.Fatalf("description = %q", call.Payload.Description)
	}

	t.Skip(crmCapture + ": contacts.phone null, legal_basis lgpd_7_v, contact_type lead")
}

func TestChatbotLeadRequiresValidEmailAndPrivacyAcknowledgment(t *testing.T) {
	t.Parallel()

	firm, site, captures := publishedSite(t)

	firm.Client.From(site+"/").Post(site+"/chatbot/leads", url.Values{
		"name": {"Marina Alves"}, "email": {"not-an-email"}, "subject": {"Dúvida"}, "description": {"Preciso de retorno."},
	}).AssertRedirectBackWithErrors("email", "privacy_acknowledged")

	captures.AssertNone(t)
}

func TestWebsiteFormErrorsAreInBrazilianPortuguese(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	site := firm.PublishedSite()

	firm.Client.PostJSON(site+"/contato", map[string]any{"email": "nao-e-email"}).AssertStatus(422).
		AssertInvalidMessage("first_name", "Informe seu nome.").
		AssertInvalidMessage("last_name", "Informe seu sobrenome.").
		AssertInvalidMessage("phone", "Informe seu telefone.").
		AssertInvalidMessage("email", "Informe um e-mail válido.").
		AssertInvalidMessage("privacy_acknowledged", "Confirme que leu o aviso de privacidade.")

	assertBookingErrors(t, firm, site)
	assertLeadErrors(t, firm, site)
}

func assertBookingErrors(t *testing.T, firm *tests.Firm, site string) {
	t.Helper()

	firm.Client.PostJSON(site+"/agendamento", map[string]any{"date": "amanhã"}).AssertStatus(422).
		AssertInvalidMessage("name", "Informe seu nome.").
		AssertInvalidMessage("email", "Informe seu e-mail.").
		AssertInvalidMessage("area", "Escolha a área de atuação.").
		AssertInvalidMessage("date", "Informe uma data válida.").
		AssertInvalidMessage("time", "Escolha o horário.")
}

func assertLeadErrors(t *testing.T, firm *tests.Firm, site string) {
	t.Helper()

	firm.Client.PostJSON(site+"/chatbot/leads", map[string]any{"email": "nao-e-email"}).AssertStatus(422).
		AssertInvalidMessage("name", "Informe seu nome.").
		AssertInvalidMessage("email", "Informe um e-mail válido.").
		AssertInvalidMessage("subject", "Informe o assunto.").
		AssertInvalidMessage("description", "Descreva sua solicitação.").
		AssertInvalidMessage("privacy_acknowledged", "Confirme que leu o aviso de privacidade.")
}

// Until the CRM wave sets the capture pipeline, a published firm's intake
// answers 503 and stores nothing; a closed firm still gets the Gate's 403, so
// the Gate runs before the unavailable pipeline.
func TestIntakeWithoutACapturePipelineIsUnavailableBehindTheGate(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	closed := "http://" + *firm.WithDomain(tests.Unique("closed") + ".example.test").Model.Domain
	form := map[string]any{
		"first_name": "Joana", "last_name": "Silva", "email": "joana@example.test", "phone": "11912345678",
		"privacy_acknowledged": true,
	}

	firm.Client.PostJSON(closed+"/contato", form).AssertStatus(http.StatusForbidden)

	open := firm.PublishedSite()
	firm.Client.PostJSON(open+"/contato", form).AssertStatus(http.StatusServiceUnavailable)
	firm.Client.PostJSON(open+"/chatbot/leads", map[string]any{
		"name": "Paula", "email": "paula@example.test", "subject": "Contato", "description": "Oi", "privacy_acknowledged": true,
	}).AssertStatus(http.StatusServiceUnavailable)
}
