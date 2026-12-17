package feature_test

import (
	"fmt"
	"net/http"
	"net/url"
	"strings"
	"testing"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestPortalAuthEnumerationSingleUseExpiryRateLimitAndTimeouts(t *testing.T) {
	t.Parallel()

	firm, admin, contact, _, mailer := setupPortalFixture(t)
	collab := firm.Staff()
	firm.Client.ActingAs(&collab.User).Post(fmt.Sprintf("/erp/crm/contacts/%d/portal/convite", contact.ID), nil).AssertStatus(http.StatusForbidden)
	firm.Client.ActingAs(&admin.User).Post(fmt.Sprintf("/erp/crm/contacts/%d/portal/convite", contact.ID), nil).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", contact.ID))
	assertPortalEnumerationAndOTPLockout(t, firm, contact.ID, mailer)
	assertPortalCooldownMagicAndIdleTimeout(t, firm, mailer)
}

func TestPortalTenantClientAndRealmIsolationEnforced(t *testing.T) {
	t.Parallel()

	firmA, adminA, contactA, caseA, mailer := setupPortalFixture(t)
	firmB, domainB := newFirmWithDomain(t)
	contactB := firmA.Contact(func(c *models.Contact) { e := "bruno@cliente.com.br"; c.Name, c.Email = "Bruno", &e })
	caseB := firmA.Case(func(c *models.LegalCase) { c.ContactID, c.PortalEnabled = &contactB.ID, true })

	firmA.Client.ActingAs(&adminA.User).Post(fmt.Sprintf("/erp/crm/contacts/%d/portal/convite", contactA.ID), nil).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", contactA.ID))
	firmA.Client.ActingAs(&adminA.User).Put(fmt.Sprintf("/erp/juridico/cases/%d/portal", caseA.ID), url.Values{"portal_enabled": {"1"}, "portal_status_summary": {"Tudo certo."}}).AssertRedirect(fmt.Sprintf("/erp/juridico/cases/%d", caseA.ID))
	firmA.Client.ActingAs(&adminA.User).Get("/portal").AssertRedirect("/portal/entrar")
	firmB.Client.Post("http://"+domainB+"/portal/entrar", url.Values{"email": {"ana@cliente.com.br"}}).AssertRedirect("/portal/codigo")
	if mailer.loginCount() != 0 {
		t.Fatalf("cross-firm login must not send mail")
	}
	assertRealmAndLogoutEverywhere(t, firmA, firmB, mailer, contactA.ID, caseA.ID, caseB.ID)
}

func TestPortalSealedCaseNeverVisibleAndCuratedVisibilityEnforced(t *testing.T) {
	t.Parallel()

	firm, admin, contact, caseA, mailer := setupPortalFixture(t)
	visDl := seedCuratedCaseItems(t, firm, admin.User.ID, caseA.ID)
	firm.Client.ActingAs(&admin.User).Post(fmt.Sprintf("/erp/crm/contacts/%d/portal/convite", contact.ID), nil).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", contact.ID))
	firm.Client.ActingAs(&admin.User).Put(fmt.Sprintf("/erp/juridico/cases/%d/portal", caseA.ID), url.Values{"portal_enabled": {"1"}, "portal_status_summary": {"Aguardando audiência."}}).AssertRedirect(fmt.Sprintf("/erp/juridico/cases/%d", caseA.ID))
	assertCuratedPortalCaseAndSeal(t, firm, admin.User.ID, caseA, visDl.FatalDeadline.String(), mailer)
}

func assertCuratedPortalCaseAndSeal(t *testing.T, firm *tests.Firm, adminID int64, caseA models.LegalCase, fatalStr string, mailer *fakePortalMailer) {
	t.Helper()
	_ = loginPortalClient(t, firm, mailer, "ana@cliente.com.br")
	body := firm.Client.Get(fmt.Sprintf("/portal/processos/%d", caseA.ID)).AssertStatus(http.StatusOK).Body
	if !strings.Contains(body, "Contestação visível") || strings.Contains(body, "Prazo interno oculto") || !strings.Contains(body, "Audiência designada") || strings.Contains(body, "Rascunho IA não aprovado") || !strings.Contains(body, fatalStr) {
		t.Fatalf("unexpected portal case body: %s", body)
	}
	freshCase, err := model.Query[models.LegalCase]().WhereEq("id", caseA.ID).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	if err := legalcase.Seal(firm.Client.Context(), &freshCase, adminID); err != nil {
		t.Fatal(err)
	}
	firm.Client.Get(fmt.Sprintf("/portal/processos/%d", caseA.ID)).AssertStatus(http.StatusNotFound)
	firm.Client.ActingAs(&models.User{ID: adminID}).Put(fmt.Sprintf("/erp/juridico/cases/%d/portal", caseA.ID), url.Values{"portal_enabled": {"1"}}).AssertInvalid("portal_enabled")
}

func TestPortalDocumentRequestUploadAndValidation(t *testing.T) {
	t.Parallel()

	firm, admin, contact, caseA, mailer := setupPortalFixture(t, withVaultDisks())
	reqOpen := insertDocRequirement(t, firm, caseA.ID, contact.ID, "Comprovante de residência", "comprovante_residencia")
	reqHidden := insertDocRequirement(t, firm, caseA.ID, contact.ID, "Documento interno", "outro")

	firm.Client.ActingAs(&admin.User).Post(fmt.Sprintf("/erp/crm/contacts/%d/portal/convite", contact.ID), nil).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", contact.ID))
	firm.Client.ActingAs(&admin.User).Put(fmt.Sprintf("/erp/juridico/cases/%d/portal", caseA.ID), url.Values{"portal_enabled": {"1"}}).AssertRedirect(fmt.Sprintf("/erp/juridico/cases/%d", caseA.ID))
	firm.Client.ActingAs(&admin.User).Put(fmt.Sprintf("/erp/juridico/processos/%d/documentos-exigidos/%d/portal", caseA.ID, reqOpen.ID),
		url.Values{"portal_requested": {"1"}, "portal_instruction": {"Envie conta de luz recente."}}).AssertRedirect(fmt.Sprintf("/erp/juridico/cases/%d", caseA.ID))
	if mailer.docReqCount() != 1 {
		t.Fatalf("expected 1 document request mail, got %d", mailer.docReqCount())
	}
	assertPortalUploadPersistsVault(t, firm, mailer, caseA.ID, reqOpen.ID, reqHidden.ID)
}

func TestPortalAuditSweepErasureAndRotation(t *testing.T) {
	// Serial: rotation disables triggers (table locks) and would deadlock parallel tests.

	firm, admin, _, _, mailer := setupPortalFixture(t)
	c := firm.Contact(func(c *models.Contact) { e := "carlos@cliente.com.br"; c.Name, c.Email = "Carlos Eliminação", &e })
	firm.Client.ActingAs(&admin.User).Post(fmt.Sprintf("/erp/crm/contacts/%d/portal/convite", c.ID), nil).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", c.ID))
	_ = loginPortalClient(t, firm, mailer, "carlos@cliente.com.br")

	assertPortalAuditAppendOnlyAndRotate(t, firm)
	firm.Client.Attempt(jobs.SweepPortal{}).AssertSucceeded()
	erased, err := crmretention.RequestErasure(firm.Client.Context(), firm.Model.ID, c.ID, admin.User.ID)
	if err != nil || !erased {
		t.Fatalf("expected erasure=true, got %v err=%v", erased, err)
	}
	assertPortalErasedForContact(t, firm, c.ID)
}

func TestChangingCaseContactIdResetsPortalVisibilityAndIgnoresXff(t *testing.T) {
	t.Parallel()

	firm, admin, clientA, _, _ := setupPortalFixture(t)
	clientB := firm.Contact(func(c *models.Contact) { e := "b@portal.test"; c.Name, c.Email = "Cliente B", &e })
	lc, pubRow := seedReassignableCase(t, firm, admin.User.ID, clientA.ID)

	firm.Client.ActingAs(&admin.User).PutJSON(fmt.Sprintf("/erp/juridico/cases/%d", lc.ID), map[string]any{
		"case_type": "judicial", "status": "active", "title": "Processo Transferível", "contact_id": clientB.ID, "is_sealed": false,
	}).AssertRedirect(fmt.Sprintf("/erp/juridico/cases/%d", lc.ID))
	assertPortalResetAfterReassign(t, firm, lc.ID, pubRow.ID, clientB.ID)
	firm.Client.WithHeader("X-Forwarded-For", "203.0.113.99").Post("/portal/entrar", url.Values{"email": {"ana@cliente.com.br"}}).AssertRedirect("/portal/codigo")
}

func seedReassignableCase(t *testing.T, firm *tests.Firm, adminID, clientAID int64) (models.LegalCase, models.Publication) {
	t.Helper()
	summaryEnc := crypt.NewEncrypted("Resumo para Cliente A")
	lc := firm.Case(func(c *models.LegalCase) {
		c.ContactID, c.Title, c.PortalEnabled, c.PortalStatusSummary = &clientAID, "Processo Transferível", true, &summaryEnc
	})
	pubSum, now := crypt.NewEncrypted("Movimento visível"), date.Now(firm.Client.Context())
	pubRow := firm.Publication(func(p *models.Publication) {
		p.Status, p.LegalCaseID, p.PortalVisible = models.PublicationMatched, &lc.ID, true
		p.PortalSummary, p.PortalSummaryApprovedBy, p.PortalSummaryApprovedAt = &pubSum, &adminID, &now
	})
	return lc, pubRow
}

func assertPortalCooldownMagicAndIdleTimeout(t *testing.T, firm *tests.Firm, mailer *fakePortalMailer) {
	t.Helper()
	firm.Client.Post("/portal/entrar", url.Values{"email": {"ana@cliente.com.br"}}).AssertRedirect("/portal/codigo")
	if mailer.loginCount() != 1 {
		t.Fatalf("cooldown should suppress second mail, got %d", mailer.loginCount())
	}
	firm.Client.Travel(61 * time.Second)
	firm.Client.Post("/portal/entrar", url.Values{"email": {"ana@cliente.com.br"}}).AssertRedirect("/portal/codigo")
	freshMagic := magicTokenFromURL(t, mailer.lastLogin(t).MagicURL)

	loginRes := firm.Client.WithoutRedirects().Get("/portal/magic?token=" + freshMagic).AssertRedirect("/portal")
	loginRes.AssertHeader("Cache-Control", "private, no-store").AssertHeader("X-Robots-Tag", "noindex, nofollow")
	_ = extractPortalCookie(t, loginRes.Header.Values("Set-Cookie"))
	firm.Client.Get("/portal/magic?token=" + freshMagic).AssertRedirect("/portal/entrar")
	firm.Client.Get("/portal").AssertStatus(http.StatusOK).AssertHeader("Cache-Control", "private, no-store")
	firm.Client.Travel(31 * time.Minute)
	firm.Client.Get("/portal").AssertRedirect("/portal/entrar")
	_ = db.Exec
	_ = model.Query[models.PortalLoginToken]()
}
