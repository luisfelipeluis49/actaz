package feature_test

import (
	"context"
	"fmt"
	"net/url"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/tests"
)

func newDedupeSite(t *testing.T) (*tests.Firm, string) {
	t.Helper()
	firm := tests.NewFirm(t)
	services.From(firm.Client.Context()).SiteCapturer = crmcapture.SiteCapturer{}

	return firm, firm.PublishedSite()
}

func submitContactForm(firm *tests.Firm, site, email, phone, consentFlag string) *webtest.Response {
	return submitContactFormFrom(firm.Client, site, "192.0.2.42", email, phone, consentFlag)
}

func submitContactFormFrom(client *laraveltest.Client, site, ip, email, phone, consentFlag string) *webtest.Response {
	return client.From(site+"/contato").WithIP(ip).WithHeader("User-Agent", "CRM integration test").
		WithoutRedirects().Post(site+"/contato", url.Values{
		"first_name": {"Contato"}, "last_name": {"Teste"}, "email": {email}, "phone": {phone},
		"message": {"Preciso revisar um contrato."}, "privacy_acknowledged": {"1"},
		"newsletter": {consentFlag}, "service_sensitive_data": {consentFlag}, "consent_text_version": {"2026-12-04.v1"},
	})
}

func contactByEmail(t *testing.T, firm *tests.Firm, email string) models.Contact {
	t.Helper()
	row, err := model.Query[models.Contact]().WhereEq("firm_id", firm.Model.ID).WhereEq("email", email).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return row
}

func mergeContact(actor *tests.Member, sourceID, targetID int64) *webtest.Response {
	return actor.Client().WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contatos/%d/mesclar", sourceID), map[string]any{
		"target_contact_id": targetID,
	})
}

func activeNewsletterGrant(t *testing.T, firm *tests.Firm, contactID int64, address string) *models.ContactConsent {
	t.Helper()
	states, err := crmcapture.NewsletterStates(firm.Client.Context(), firm.Model.ID, contactID)
	if err != nil {
		t.Fatal(err)
	}
	for i := range states {
		if states[i].Status == "active" && states[i].AuthorizedAddress != nil && *states[i].AuthorizedAddress == address {
			return &states[i]
		}
	}

	return nil
}

func assertPublicResponsesEqual(t *testing.T, a, b *webtest.Response) {
	t.Helper()
	if a.Status != b.Status || a.Body != b.Body || a.Header.Get("Location") != b.Header.Get("Location") {
		t.Fatalf("public responses differ: (%d %q) vs (%d %q)", a.Status, a.Header.Get("Location"), b.Status, b.Header.Get("Location"))
	}
	a.AssertSessionHas("status", "Recebemos sua mensagem. Em breve entraremos em contato.")
	b.AssertSessionHas("status", "Recebemos sua mensagem. Em breve entraremos em contato.")
}

func dedupeCount(t *testing.T, ctx context.Context, query string, args ...any) int64 {
	t.Helper()
	n, err := db.SelectOne[int64](ctx, query, args...)
	if err != nil {
		t.Fatal(err)
	}

	return n
}

func mustExecDedupe(t *testing.T, ctx context.Context, query string, args ...any) {
	t.Helper()
	if _, err := db.Exec(ctx, query, args...); err != nil {
		t.Fatal(err)
	}
}
