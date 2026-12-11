package feature_test

import (
	"net/http"
	"net/url"
	"testing"

	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestOnlyCurrentFirmAdministratorsCanViewAndSaveIdentity(t *testing.T) {
	t.Parallel()

	firm, other := tests.TwoFirms(t)
	captures := tests.RecordCaptures(t, firm.Client)
	site, otherSite := firm.PublishedSite(), other.WithDomain(tests.Unique("other")+".example.test")
	firm.SetIdentity(models.PublicSiteIdentity{})

	assertIdentityAccess(t, firm, other)
	firm.Client.Get("http://"+*otherSite.Model.Domain+"/contato").AssertInertia("Site/Contact").AssertProp("publicIdentity", nil)

	adminClient(firm).Get(identitySettings).AssertOK().AssertInertia("Erp/Adm/SiteIdentity").
		AssertProp("identity.website_assistant_enabled", false).
		AssertProp("identity.transfer_settings_revision", 0).
		AssertProp("identity.transfer_destination_countries", models.DefaultWebsiteTransferDestination)

	adminClient(firm).PatchJSON(identityPathOf(firm), validSettings()).AssertRedirect(identitySettings)
	assertPublishedEverywhere(t, firm, site)
	assertIdentityClosesWithoutRevocationContact(t, firm, site, captures)
}

// assertIdentityAccess: guests go to login, other roles get 403, and another
// firm's ID is a 404 whatever the role.
func assertIdentityAccess(t *testing.T, firm, other *tests.Firm) {
	t.Helper()

	lawyer, target := firm.Lawyer().Client(), identityPathOf(firm)

	firm.Guest().WithoutRedirects().Get(identitySettings).AssertStatus(http.StatusFound)
	lawyer.Get(identitySettings).AssertStatus(http.StatusForbidden)
	lawyer.PatchJSON(target, validSettings()).AssertStatus(http.StatusForbidden)
	adminClient(firm).PatchJSON(identityPathOf(other), validSettings()).AssertStatus(http.StatusNotFound)
}

func assertPublishedEverywhere(t *testing.T, firm *tests.Firm, site string) {
	t.Helper()

	for _, path := range []string{"/", "/contato", "/agendamento", "/atuacao/direito-tributario", "/privacidade"} {
		firm.Client.Get(site+path).AssertOK().
			AssertProp("publicIdentity.name", "Sociedade Exemplo").
			AssertProp("publicIdentity.registrations", []any{"OAB/SP 1234", "OAB/RJ 5678B"})
	}

	firm.Client.Get(site+"/privacidade").AssertProp("assistantEnabled", false).
		AssertProp("controller.email", "privacidade@example.test").
		AssertProp("controller.phone", "+5511999876543")

	if countActivity(t, firm, "firm.site_identity_updated") != 1 {
		t.Fatal("the identity save must be audited once")
	}
}

func assertIdentityClosesWithoutRevocationContact(t *testing.T, firm *tests.Firm, site string, captures *tests.Captures) {
	t.Helper()

	admin, target := adminClient(firm), identityPathOf(firm)

	admin.PatchJSON(target, map[string]any{"responsible_name": "Sociedade Exemplo", "registrations": "SP 1234"}).
		AssertRedirect(identitySettings)
	firm.Client.Get(site+"/contato").AssertProp("publicIdentity", nil)
	admin.Get("/erp").AssertInertia("Erp/Dashboard").AssertProp("siteIdentity.missing", []any{"revocation_contact"})
	firm.Lawyer().Client().Get("/erp").AssertProp("siteIdentity", nil)

	admin.PatchJSON(target, map[string]any{
		"responsible_name": "Sociedade Exemplo", "registrations": "SP 1234", "revocation_phone": "+55 (11) 99987-6543",
	}).AssertRedirect(identitySettings)
	firm.Client.Get(site+"/contato").AssertProp("publicIdentity.name", "Sociedade Exemplo")
	assertPublishedFirmReceivesContacts(t, firm, site, captures)
}

func assertPublishedFirmReceivesContacts(t *testing.T, firm *tests.Firm, site string, captures *tests.Captures) {
	t.Helper()

	firm.Client.From(site+"/contato").Post(site+"/contato", url.Values{
		"first_name": {"Joana"}, "last_name": {"Silva"}, "phone": {"11912345678"}, "email": {"joana@example.test"},
		"privacy_acknowledged": {"1"},
	}).AssertRedirectBackWithoutErrors()

	if call := captures.One(t); call.FirmID != firm.Model.ID {
		t.Fatalf("the published firm must receive the contact: %+v", call)
	}
}

func TestInvalidOabSectionsAndRevocationContactsAreRejected(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, target := adminClient(firm), identityPathOf(firm)

	for _, c := range [][2]string{
		{"registrations", "XX 1234"}, {"registrations", "SP 0000"},
		{"revocation_email", "sem-arroba"}, {"revocation_email", "lgpd#equipe@example.test"},
		{"revocation_email", "lgpd?equipe@example.test"}, {"revocation_email", "lgpd%equipe@example.test"},
		{"revocation_email", "lgpd..equipe@example.test"},
		{"revocation_phone", "+55 (11) 0000-0000"}, {"revocation_phone", "+55 (20) 99987-6543"},
		{"revocation_phone", "+1 415 555 0123"}, {"revocation_phone", "(11) 89987-6543"},
	} {
		payload := validSettings()
		payload[c[0]] = c[1]

		admin.PatchJSON(target, payload).AssertStatus(http.StatusUnprocessableEntity).AssertInvalid(c[0])
	}
}

func TestIdentitySettingsRejectUnknownKeys(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := adminClient(firm)
	payload := validSettings()
	payload["published"] = true

	admin.PatchJSON(identityPathOf(firm), payload).AssertStatus(http.StatusUnprocessableEntity)

	if firm.Identity().ResponsibleName != nil {
		t.Fatal("a rejected save must not write anything")
	}

	admin.Get(identitySettings).AssertOK().AssertInertia("Erp/Adm/SiteIdentity").
		AssertProp("identity.responsible_name", nil)
}

func TestClearingTransferDestinationClearsThePrivacyDisclosureAndBlocksEnable(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	site, admin, target := firm.PublishedSite(), adminClient(firm), identityPathOf(firm)
	admin.PatchJSON(target, validSettings()).AssertRedirect(identitySettings)

	assertOmittedDestinationIsKept(t, firm)
	clearDestination(admin, target)
	assertDestinationCleared(t, firm)

	firm.Client.Get(site+"/privacidade").AssertOK().AssertProp("assistantEnabled", false).
		AssertProp("assistantTransfer.destination_countries", nil)
	admin.PostJSON(target+"/website-assistant", map[string]any{"action": "enable", "transfer_settings_revision": 2}).
		AssertStatus(http.StatusUnprocessableEntity).AssertInvalidMessage("transfer_destination_countries", needsTransfer)
}

// assertOmittedDestinationIsKept: a partial save, with no destination field,
// preserves the saved value.
func assertOmittedDestinationIsKept(t *testing.T, firm *tests.Firm) {
	t.Helper()

	adminClient(firm).PatchJSON(identityPathOf(firm), map[string]any{
		"responsible_name": "Sociedade Exemplo", "registrations": "SP 1234", "revocation_email": "privacidade@example.test",
	}).AssertRedirect(identitySettings)

	if got := firm.Identity().TransferDestinationCountries; got == nil || *got != defaultDestination {
		t.Fatalf("destination = %v, want it preserved", got)
	}
}

func assertDestinationCleared(t *testing.T, firm *tests.Firm) {
	t.Helper()

	if cleared := firm.Identity(); cleared.TransferDestinationCountries != nil || cleared.TransferSettingsRevision != 2 {
		t.Fatalf("cleared = %+v", cleared)
	}
}

// clearDestination sends the destination countries explicitly empty, which
// clears them (omitting the field keeps them).
func clearDestination(admin *laraveltest.Client, target string) {
	admin.Patch(target, url.Values{
		"responsible_name": {"Sociedade Exemplo"}, "registrations": {"SP 1234"},
		"revocation_email":   {"privacidade@example.test"},
		"transfer_mechanism": {"anpd_standard_contractual_clauses"}, "transfer_destination_countries": {""},
	}).AssertRedirect(identitySettings)
}

// The institutional e-mail is the legacy channel of the demo firm alone, found
// by its slug, so this test takes that slug and must not run in parallel.
func TestPrivacyKeepsThePreviouslyPublishedChannelWhileIntakeIsClosed(t *testing.T) {
	firm := tests.NewFirm(t).WithSlug("gammaro-goncalves")
	domain := *firm.WithDomain(tests.Unique("closed") + ".example.test").Model.Domain
	privacy := "http://" + domain + "/privacidade"

	firm.Client.Get(privacy).AssertOK().
		AssertProp("controller.uses_institutional_email", true).
		AssertProp("publicIdentity", nil)

	other := firm.Another().WithSlug(tests.Unique("outro")).WithPhone("(99) 3234-5678")
	otherPrivacy := "http://" + *other.WithDomain(tests.Unique("outro") + ".example.test").Model.Domain + "/privacidade"

	firm.Client.Get(otherPrivacy).AssertOK().
		AssertProp("controller.uses_institutional_email", false).
		AssertProp("controller.phone", "+559932345678").
		AssertProp("publicIdentity", nil)
}

// The firm's consents make the revocation channel mandatory (LGPD art. 8 §5):
// the last e-mail or phone cannot be removed unless the firm keeps a legacy
// channel (the demo slug's institutional e-mail, or a valid institutional phone).
func TestSettingsCannotRemoveTheLastRevocationChannelForExistingConsents(t *testing.T) {
	firm := tests.NewFirm(t).WithSlug("gammaro-goncalves").WithConsent()
	domain := "http://" + *firm.WithDomain(tests.Unique("consent") + ".example.test").Model.Domain
	admin, target := adminClient(firm), identityPathOf(firm)
	noContact := map[string]any{"responsible_name": "Sociedade Exemplo", "registrations": "SP 1234"}

	admin.PatchJSON(target, noContact).AssertRedirect(identitySettings)
	firm.Client.Get(domain+"/privacidade").AssertOK().AssertProp("controller.uses_institutional_email", true)
	admin.PatchJSON(target, validSettings()).AssertRedirect(identitySettings)

	firm.WithSlug(tests.Unique("another-firm"))
	admin.PatchJSON(target, noContact).AssertStatus(http.StatusUnprocessableEntity).
		AssertInvalidMessage("revocation_email", "Mantenha um e-mail ou telefone para pedidos de revogação de consentimento.")
	firm.Client.Get(domain+"/privacidade").AssertOK().AssertProp("controller.email", "privacidade@example.test")

	firm.WithPhone("(11) 3234-5678")
	admin.PatchJSON(target, noContact).AssertRedirect(identitySettings)
	firm.Client.Get(domain+"/privacidade").AssertOK().
		AssertProp("controller.phone", "+551132345678").AssertProp("publicIdentity", nil)
}
