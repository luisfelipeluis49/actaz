package feature_test

import (
	"net/http"
	"net/url"
	"strings"
	"testing"

	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/siteassistant"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	needsTransfer  = "Preencha e salve o mecanismo e os países de destino antes de ativar o assistente."
	staleTransfer  = "Os dados de transferência internacional foram alterados por outro usuário. Recarregue a página e confirme novamente."
	lockedTransfer = "Desative o assistente antes de alterar os dados de transferência internacional."
)

// enabledIdentity is a published identity whose assistant opt-in carries its
// whole evidence, as if admin had confirmed it.
func enabledIdentity(admin int64) models.PublicSiteIdentity {
	identity := tests.PublishedIdentity()
	identity.WebsiteAssistantEnabled = true
	identity.TransferBasisConfirmedOn = tests.Text("2026-12-05")
	identity.TransferBasisConfirmedBy = &admin
	identity.TransferMechanism = tests.Text(models.TransferMechanismANPD)
	identity.TransferDestinationCountries = tests.Text(defaultDestination)

	return identity
}

func enableForm(revision string) url.Values {
	return url.Values{"action": {"enable"}, "transfer_settings_revision": {revision}}
}

// closedIntake is every public submission a firm without an assistant or a
// published identity must refuse, with the throttle limit of its route.
var closedIntake = map[string]struct {
	payload map[string]any
	limit   int
}{
	"/contato": {map[string]any{
		"first_name": "Joana", "last_name": "Silva", "email": "joana@example.test", "phone": "11912345678", "privacy_acknowledged": true,
	}, 5},
	"/agendamento": {map[string]any{
		"name": "Marina Silva", "email": "marina@example.test", "phone": "11987654321",
		"area": "direito-do-trabalho", "date": "2027-01-15", "time": "10:00", "privacy_acknowledged": true,
	}, 5},
	"/chatbot/leads": {map[string]any{
		"name": "Paula Silva", "email": "paula@example.test", "subject": "Contato",
		"description": "Gostaria de conversar.", "privacy_acknowledged": true,
	}, 5},
	"/chatbot/messages": {map[string]any{"message": "Olá"}, 20},
}

func assertPagesHideTheIdentity(firm *tests.Firm, base string) {
	for _, path := range []string{"/", "/contato", "/agendamento", "/privacidade"} {
		firm.Client.Get(base+path).AssertOK().AssertProp("publicIdentity", nil)
	}
}

func TestUnconfiguredFirmBlocksAllSiteIntakeBeforeProcessing(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withGemini())
	assistant := tests.RegisterAssistant(t, firm.Client, siteassistant.Completion{Content: "Olá, como posso ajudar?", Model: "m", RequestID: "r"})
	captures := tests.RecordCaptures(t, firm.Client)
	base := "http://" + *firm.WithDomain(tests.Unique("blocked") + ".example.test").Model.Domain

	assertPagesHideTheIdentity(firm, base)
	assertGateRunsBeforeTheThrottle(firm, base)
	captures.AssertNone(t)
	assistant.AssertCalls(t, 0)

	firm.SetIdentity(enabledIdentity(firm.Admin().User.ID))
	assertOpenIntake(firm, base)
	assistant.AssertCalls(t, 1)
	captures.AssertCount(t, 3)
}

// assertGateRunsBeforeTheThrottle posts past each route's limit: the answer is
// always the Gate's 403 and never carries a rate-limit counter.
func assertGateRunsBeforeTheThrottle(firm *tests.Firm, base string) {
	for path, submission := range closedIntake {
		for range submission.limit + 1 {
			firm.Client.PostJSON(base+path, submission.payload).
				AssertStatus(http.StatusForbidden).AssertHeaderMissing("X-RateLimit-Remaining")
		}
	}
}

func assertOpenIntake(firm *tests.Firm, base string) {
	for path, submission := range closedIntake {
		response := firm.Client.From(base+path).PostJSON(base+path, submission.payload)
		if path == "/chatbot/messages" {
			response.AssertOK().AssertHeader("X-RateLimit-Remaining", "19")

			continue
		}

		response.AssertRedirectBackWithoutErrors()
	}
}

func enableThroughTheForm(admin *laraveltest.Client, target string) {
	admin.PostJSON(target+"/website-assistant", map[string]any{"action": "enable"}).
		AssertStatus(http.StatusUnprocessableEntity).AssertInvalidMessage("transfer_destination_countries", needsTransfer)
	saveTransferForm(admin, target)
	admin.Get(identitySettings).AssertOK().AssertProp("identity.transfer_settings_revision", 1)
	admin.Post(target+"/website-assistant", enableForm("1")).AssertRedirect(identitySettings)
}

func TestWebsiteAssistantTransferConfirmationIsFirmScopedAndAudited(t *testing.T) {
	t.Parallel()

	firmA, firmB := tests.TwoFirms(t, withGemini())
	assistant := tests.RegisterAssistant(t, firmA.Client, siteassistant.Completion{Content: "Olá!", Model: "m", RequestID: "firm-a-chat"})
	siteA, siteB := firmA.PublishedSite(), firmB.PublishedSite()
	admin, target := adminClient(firmA), identityPathOf(firmA)

	enableThroughTheForm(admin, target)

	enabled := firmA.Identity()
	if !enabled.WebsiteAssistantIsEnabled() || enabled.TransferBasisConfirmedBy == nil {
		t.Fatalf("the opt-in lost its evidence: %+v", enabled)
	}

	assertTransferLockedWhileEnabled(t, firmA, enabled)
	assertAssistantIsolatedPerFirm(t, firmA, firmB, siteA, siteB, assistant)
}

// saveTransferForm saves the identity as a browser form would send it.
func saveTransferForm(admin *laraveltest.Client, target string) {
	admin.Patch(target, url.Values{
		"responsible_name": {"Sociedade Exemplo"}, "registrations": {"SP 1234"}, "revocation_email": {"privacidade@example.test"},
		"transfer_mechanism": {models.TransferMechanismANPD}, "transfer_destination_countries": {defaultDestination},
	}).AssertRedirect(identitySettings)
}

// assertTransferLockedWhileEnabled: changing the destination of an enabled
// assistant is refused and leaves the evidence and the audit trail intact.
func assertTransferLockedWhileEnabled(t *testing.T, firm *tests.Firm, enabled models.PublicSiteIdentity) {
	t.Helper()

	adminClient(firm).PatchJSON(identityPathOf(firm), settingsWithDestination("Canadá")).AssertStatus(http.StatusUnprocessableEntity).
		AssertInvalidMessage("transfer_destination_countries", lockedTransfer)

	after := firm.Identity()
	if !after.WebsiteAssistantEnabled || *after.TransferBasisConfirmedOn != *enabled.TransferBasisConfirmedOn {
		t.Fatal("a refused edit must leave the opt-in untouched")
	}

	rows := activityRows(t, firm, "firm.website_assistant_enabled")
	if len(rows) != 1 || rows[0].UserID == nil || !strings.Contains(rows[0].Metadata, `"kind":"website_assistant_enabled"`) {
		t.Fatalf("enable audit = %+v", rows)
	}
}

func assertAssistantIsolatedPerFirm(t *testing.T, firmA, firmB *tests.Firm, siteA, siteB string, assistant *tests.FakeAssistant) {
	t.Helper()

	firmA.Client.PostJSON(siteA+"/chatbot/messages", map[string]any{"message": "Olá"}).
		AssertOK().AssertExactJSON(map[string]any{"reply": "Olá!"})
	firmB.Client.PostJSON(siteB+"/chatbot/messages", map[string]any{"message": "Olá"}).
		AssertStatus(http.StatusServiceUnavailable).
		AssertExactJSON(map[string]any{"unavailable": true, "reply": notConfiguredReply})
	assistant.AssertCalls(t, 1)

	firmA.Client.Get(siteA+"/privacidade").AssertProp("assistantEnabled", true).
		AssertProp("assistantTransfer.destination_countries", defaultDestination).
		AssertProp("assistantTransfer.mechanism", models.TransferMechanismANPD)
	firmB.Client.Get(siteB+"/privacidade").AssertProp("assistantEnabled", false)
	assertUnpublishingStopsTheAssistant(t, firmA, siteA, assistant)
}

// assertUnpublishingStopsTheAssistant removes the revocation channel, which
// unpublishes the identity: the disclosure and the chat close with it.
func assertUnpublishingStopsTheAssistant(t *testing.T, firm *tests.Firm, site string, assistant *tests.FakeAssistant) {
	t.Helper()

	identity := firm.Identity()
	identity.RevocationEmail, identity.RevocationPhone = nil, nil
	firm.SetIdentity(identity)

	firm.Client.Get(site+"/privacidade").AssertProp("assistantEnabled", false)
	firm.Client.PostJSON(site+"/chatbot/messages", map[string]any{"message": "Olá"}).AssertStatus(http.StatusForbidden)
	assistant.AssertCalls(t, 1)
}

// Two administrators with stale forms must not undo each other: an identity
// form has no assistant controls, so saving it never re-enables the assistant.
func TestStaleIdentitySaveCannotReEnableTheAssistantAfterAnotherAdminDisablesIt(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	adminA, adminB := firm.Admin(), firm.Admin()
	clientA, clientB := adminA.Client().WithoutRedirects(), adminB.Client().WithoutRedirects()
	target := identityPathOf(firm)

	clientA.PatchJSON(target, validSettings()).AssertRedirect(identitySettings)
	clientA.Post(target+"/website-assistant", enableForm("1")).AssertRedirect(identitySettings)
	before := firm.Identity()

	clientB.Post(target+"/website-assistant", url.Values{"action": {"disable"}}).AssertRedirect(identitySettings)
	clientA.PatchJSON(target, validSettings()).AssertRedirect(identitySettings)

	assertEvidenceKept(t, before, firm.Identity())
	assertEnableThenDisableAudit(t, firm, adminA.User.ID, adminB.User.ID)
}

// assertEvidenceKept: the stale save left the assistant disabled and kept the
// date and user that confirmed the transfer basis.
func assertEvidenceKept(t *testing.T, before, after models.PublicSiteIdentity) {
	t.Helper()

	if !before.WebsiteAssistantEnabled || after.WebsiteAssistantEnabled ||
		*after.TransferBasisConfirmedOn != *before.TransferBasisConfirmedOn || *after.TransferBasisConfirmedBy != *before.TransferBasisConfirmedBy {
		t.Fatalf("a stale save changed the opt-in: before %+v, after %+v", before, after)
	}
}

func assertEnableThenDisableAudit(t *testing.T, firm *tests.Firm, enabler, disabler int64) {
	t.Helper()

	enabled, disabled := activityRows(t, firm, "firm.website_assistant_enabled"), activityRows(t, firm, "firm.website_assistant_disabled")
	if len(enabled) != 1 || len(disabled) != 1 || *enabled[0].UserID != enabler || *disabled[0].UserID != disabler {
		t.Fatalf("audit = %+v / %+v", enabled, disabled)
	}

	if !strings.Contains(disabled[0].Metadata, `"kind":"website_assistant_disabled"`) {
		t.Fatalf("disable metadata = %s", disabled[0].Metadata)
	}
}

func staleEnable(adminA, adminB *laraveltest.Client, target string) {
	adminA.PatchJSON(target, validSettings()).AssertRedirect(identitySettings)
	adminA.Get(identitySettings).AssertOK().AssertProp("identity.transfer_settings_revision", 1)

	adminB.PatchJSON(target, settingsWithDestination("Estados Unidos e União Europeia")).AssertRedirect(identitySettings)

	adminA.PostJSON(target+"/website-assistant", map[string]any{"action": "enable", "transfer_settings_revision": 1}).
		AssertStatus(http.StatusUnprocessableEntity).AssertInvalidMessage("transfer_destination_countries", staleTransfer)
}

func TestStaleTransferRevisionRejectsAssistantEnableWithoutRecordingOrSending(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t, withGemini())
	assistant := tests.RegisterAssistant(t, firm.Client, siteassistant.Completion{})
	site := firm.PublishedSite()
	adminA, adminB := adminClient(firm), adminClient(firm)
	target := identityPathOf(firm)

	staleEnable(adminA, adminB, target)

	assertNothingEnabled(t, firm)
	firm.Client.PostJSON(site+"/chatbot/messages", map[string]any{"message": "Olá"}).AssertStatus(http.StatusServiceUnavailable)
	assistant.AssertCalls(t, 0)
}

func assertNothingEnabled(t *testing.T, firm *tests.Firm) {
	t.Helper()

	identity := firm.Identity()
	if identity.WebsiteAssistantEnabled || identity.TransferBasisConfirmedOn != nil || identity.TransferBasisConfirmedBy != nil ||
		identity.TransferSettingsRevision != 2 || *identity.TransferDestinationCountries != "Estados Unidos e União Europeia" {
		t.Fatalf("identity = %+v", identity)
	}

	if countActivity(t, firm, "firm.website_assistant_enabled") != 0 {
		t.Fatal("a refused enable must not be audited")
	}
}

func TestOnlyCurrentFirmAdministratorsCanToggleTheWebsiteAssistant(t *testing.T) {
	t.Parallel()

	firm, other := tests.TwoFirms(t)
	target := identityPathOf(firm)
	adminClient(firm).PatchJSON(target, validSettings()).AssertRedirect(identitySettings)
	other.SetIdentity(firm.Identity())

	firm.Guest().WithoutRedirects().Post(target+"/website-assistant", enableForm("1")).AssertStatus(http.StatusFound)
	firm.Lawyer().Client().Post(target+"/website-assistant", enableForm("1")).AssertStatus(http.StatusForbidden)
	adminClient(firm).Post(identityPathOf(other)+"/website-assistant", enableForm("1")).AssertStatus(http.StatusNotFound)

	for _, checked := range []*tests.Firm{firm, other} {
		assertNothingToggled(t, checked)
	}
}

func assertNothingToggled(t *testing.T, firm *tests.Firm) {
	t.Helper()

	identity := firm.Identity()
	if identity.WebsiteAssistantEnabled || identity.TransferBasisConfirmedOn != nil || identity.TransferBasisConfirmedBy != nil {
		t.Fatalf("firm %d was changed: %+v", firm.Model.ID, identity)
	}

	if countActivity(t, firm, "firm.website_assistant_enabled")+countActivity(t, firm, "firm.website_assistant_disabled") != 0 {
		t.Fatalf("firm %d was audited", firm.Model.ID)
	}
}
