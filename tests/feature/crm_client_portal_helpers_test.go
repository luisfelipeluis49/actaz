package feature_test

import (
	"context"
	"fmt"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/portal"
	"github.com/luisfelipeluis49/actaz/support/portalmail"
	"github.com/luisfelipeluis49/actaz/tests"
)

type fakePortalMailer struct {
	mu      sync.Mutex
	logins  []portalmail.LoginCodeMail
	docReqs []portalmail.DocumentRequestMail
}

func (f *fakePortalMailer) SendLoginCode(_ context.Context, msg portalmail.LoginCodeMail) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.logins = append(f.logins, msg)
	return nil
}

func (f *fakePortalMailer) SendDocumentRequest(_ context.Context, msg portalmail.DocumentRequestMail) error {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.docReqs = append(f.docReqs, msg)
	return nil
}

func (f *fakePortalMailer) loginCount() int {
	f.mu.Lock()
	defer f.mu.Unlock()
	return len(f.logins)
}

func (f *fakePortalMailer) lastLogin(t testing.TB) portalmail.LoginCodeMail {
	t.Helper()
	f.mu.Lock()
	defer f.mu.Unlock()
	if len(f.logins) == 0 {
		t.Fatal("expected at least one LoginCodeMail")
	}
	return f.logins[len(f.logins)-1]
}

func (f *fakePortalMailer) docReqCount() int {
	f.mu.Lock()
	defer f.mu.Unlock()
	return len(f.docReqs)
}

func setupPortalFixture(t testing.TB, opts ...laraveltest.Option) (*tests.Firm, *tests.Member, models.Contact, models.LegalCase, *fakePortalMailer) {
	t.Helper()
	firm := tests.NewFirm(t, opts...)
	mailer := &fakePortalMailer{}
	svc := services.From(firm.Client.Context())
	svc.PortalMailer = mailer
	svc.Settings.DefaultFirmSlug = firm.Model.Slug
	admin := firm.Admin()
	contact := firm.Contact(func(c *models.Contact) {
		email := "ana@cliente.com.br"
		c.Name, c.Email = "Ana Cliente", &email
	})
	lc := firm.Case(func(c *models.LegalCase) {
		num := "1000111-22.2026.8.26.0100"
		c.ContactID, c.Title, c.CaseNumber = &contact.ID, "Ação Indenizatória", &num
	})
	return firm, admin, contact, lc, mailer
}

func loginPortalClient(t testing.TB, firm *tests.Firm, mailer *fakePortalMailer, email string) string {
	t.Helper()
	firm.Client.Post("/portal/entrar", url.Values{"email": {email}}).AssertRedirect("/portal/codigo")
	otp := mailer.lastLogin(t).OTPCode
	resp := firm.Client.WithoutRedirects().Post("/portal/codigo", url.Values{"email": {email}, "code": {otp}}).AssertRedirect("/portal")
	return extractPortalCookie(t, resp.Header.Values("Set-Cookie"))
}

func extractPortalCookie(t testing.TB, setCookies []string) string {
	t.Helper()
	for _, raw := range setCookies {
		if !strings.HasPrefix(raw, "actaz_portal_session=") {
			continue
		}
		val := strings.SplitN(strings.TrimPrefix(raw, "actaz_portal_session="), ";", 2)[0]
		if val != "" {
			return val
		}
	}
	t.Fatal("missing actaz_portal_session cookie")
	return ""
}

func magicTokenFromURL(t testing.TB, magicURL string) string {
	t.Helper()
	parts := strings.SplitN(magicURL, "token=", 2)
	if len(parts) != 2 || parts[1] == "" {
		t.Fatalf("invalid magic_url: %q", magicURL)
	}
	return parts[1]
}

func insertDocRequirement(t testing.TB, firm *tests.Firm, caseID, contactID int64, label, kind string) models.DocumentRequirement {
	t.Helper()
	enc, err := crypt.EncryptString(firm.Client.Context(), label)
	if err != nil {
		t.Fatal(err)
	}
	id, err := db.SelectOne[int64](firm.Client.Context(), `INSERT INTO document_requirements
(firm_id, legal_case_id, contact_id, label_encrypted, expected_kind, status, manual_validation, portal_requested, created_at, updated_at)
VALUES (?, ?, ?, ?, ?, 'pendente', FALSE, FALSE, NOW(), NOW()) RETURNING id`,
		firm.Model.ID, caseID, contactID, enc, kind)
	if err != nil {
		t.Fatal(err)
	}
	req, err := model.Query[models.DocumentRequirement]().WhereEq("id", id).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	return req
}

func uploadPortalPDF(t testing.TB, firm *tests.Firm, reqID int64, status int) {
	t.Helper()
	pdf := []byte("%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n")
	firm.Client.WithHeader("Sec-Fetch-Site", "same-origin").
		Upload(fmt.Sprintf("/portal/solicitacoes/%d/upload", reqID), nil, webtest.File{
			Field: "file", Name: "doc.pdf", Content: pdf,
		}).AssertStatus(status)
}

func assertPortalEnumerationAndOTPLockout(t testing.TB, firm *tests.Firm, contactID int64, mailer *fakePortalMailer) {
	t.Helper()
	firm.Client.Post("/portal/entrar", url.Values{"email": {"naoexiste@cliente.com.br"}}).AssertRedirect("/portal/codigo")
	if mailer.loginCount() != 0 {
		t.Fatalf("expected 0 emails for unknown contact")
	}
	firm.Client.Post("/portal/entrar", url.Values{"email": {"ana@cliente.com.br"}}).AssertRedirect("/portal/codigo")
	sent := mailer.lastLogin(t)
	tok, err := model.Query[models.PortalLoginToken]().WhereEq("contact_id", contactID).First(firm.Client.Context())
	if err != nil || tok.MagicTokenHash == magicTokenFromURL(t, sent.MagicURL) || tok.OtpCodeHash == sent.OTPCode {
		t.Fatalf("tokens must be hashed, err=%v", err)
	}
	for range 5 {
		firm.Client.Post("/portal/codigo", url.Values{"email": {"ana@cliente.com.br"}, "code": {"999999"}}).AssertInvalid("code")
	}
	firm.Client.Post("/portal/codigo", url.Values{"email": {"ana@cliente.com.br"}, "code": {sent.OTPCode}}).AssertInvalid("code")
}

func newFirmWithDomain(t testing.TB) (*tests.Firm, string) {
	t.Helper()
	firmB := tests.NewFirm(t)
	domainB := tests.Unique("firm-b") + ".test"
	if err := model.Update(firmB.Client.Context(), &firmB.Model, db.Values{"domain": domainB}); err != nil {
		t.Fatal(err)
	}
	return firmB, domainB
}

func assertRealmAndLogoutEverywhere(t testing.TB, firmA, firmB *tests.Firm, mailer *fakePortalMailer, contactAID, caseAID, caseBID int64) {
	t.Helper()
	_ = loginPortalClient(t, firmA, mailer, "ana@cliente.com.br")
	firmA.Client.WithoutRedirects().Get("/erp").AssertRedirect("/login")
	firmA.Client.WithoutRedirects().Get(fmt.Sprintf("/portal/processos/%d", caseAID)).AssertStatus(http.StatusOK)
	firmA.Client.WithoutRedirects().Get(fmt.Sprintf("/portal/processos/%d", caseBID)).AssertStatus(http.StatusNotFound)
	firmB.Client.ActingAs(&firmB.Admin().User).Post(fmt.Sprintf("/erp/crm/contacts/%d/portal/convite", contactAID), nil).AssertStatus(http.StatusNotFound)

	logoutRes := firmA.Client.WithoutRedirects().Post("/portal/sair-de-todos", nil).AssertRedirect("/portal/entrar")
	setCookies := strings.Join(logoutRes.Header.Values("Set-Cookie"), "; ")
	if !strings.Contains(setCookies, "actaz_portal_session=") || !strings.Contains(setCookies, "Path=/portal") {
		t.Fatalf("expected cleared portal cookie with Path=/portal, got %q", setCookies)
	}
	firmA.Client.Get("/portal").AssertRedirect("/portal/entrar")
}

func seedCuratedCaseItems(t testing.TB, firm *tests.Firm, adminID, caseID int64) models.Deadline {
	t.Helper()
	visDl := firm.Deadline(caseID, func(d *models.Deadline) { d.Title, d.PortalVisible = "Contestação visível", true })
	firm.Deadline(caseID, func(d *models.Deadline) { d.Title, d.PortalVisible = "Prazo interno oculto", false })
	visSum, draftSum := crypt.NewEncrypted("Audiência designada para 20/03."), crypt.NewEncrypted("Rascunho IA não aprovado")
	now := date.Now(firm.Client.Context())
	firm.Publication(func(p *models.Publication) {
		p.Status, p.LegalCaseID, p.PortalVisible = models.PublicationMatched, &caseID, true
		p.PortalSummary, p.PortalSummaryApprovedBy, p.PortalSummaryApprovedAt = &visSum, &adminID, &now
	})
	firm.Publication(func(p *models.Publication) {
		p.Status, p.LegalCaseID, p.PortalVisible, p.PortalSummaryDraft = models.PublicationMatched, &caseID, true, &draftSum
	})
	return visDl
}

func assertPortalUploadPersistsVault(t testing.TB, firm *tests.Firm, mailer *fakePortalMailer, caseID, reqOpenID, reqHiddenID int64) {
	t.Helper()
	_ = loginPortalClient(t, firm, mailer, "ana@cliente.com.br")
	uploadPortalPDF(t, firm, reqHiddenID, http.StatusNotFound)
	uploadPortalPDF(t, firm, reqOpenID, http.StatusOK)

	reloaded, err := model.Query[models.DocumentRequirement]().WhereEq("id", reqOpenID).First(firm.Client.Context())
	if err != nil || reloaded.VaultDocumentID == nil || reloaded.Status != "recebido" {
		t.Fatalf("expected vault_document_id and status recebido, got %+v err=%v", reloaded, err)
	}
	firm.Client.Get(fmt.Sprintf("/portal/processos/%d", caseID)).AssertStatus(http.StatusOK)
}

func assertPortalAuditAppendOnlyAndRotate(t testing.TB, firm *tests.Firm) {
	t.Helper()
	audit, err := model.Query[models.PortalAuditLog]().WhereEq("firm_id", firm.Model.ID).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	if err := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		_, err := db.Exec(ctx, "DELETE FROM portal_audit_logs WHERE id = ?", audit.ID)
		return err
	}); err == nil {
		t.Fatalf("expected append-only trigger to block DELETE on portal_audit_logs")
	}
	rotatePortalAndAssertGUC(t, firm)
}

func rotatePortalAndAssertGUC(t testing.TB, firm *tests.Firm) {
	t.Helper()
	if err := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.portal_key_rotation', 'prev', true)"); err != nil {
			return err
		}
		if _, err := portal.RotateEncryptedFields(ctx); err != nil {
			return err
		}
		guc, err := db.SelectOne[string](ctx, "SELECT current_setting('actaz.portal_key_rotation', true)")
		if err != nil || guc != "prev" {
			t.Fatalf("expected GUC restored to 'prev', got %q err=%v", guc, err)
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}

func assertPortalErasedForContact(t testing.TB, firm *tests.Firm, contactID int64) {
	t.Helper()
	if n := crmCount(t, firm, "select count(*) from portal_accesses where contact_id = ?", contactID); n != 0 {
		t.Fatalf("expected portal_accesses deleted, got %d", n)
	}
	if n := crmCount(t, firm, "select count(*) from portal_login_tokens where contact_id = ?", contactID); n != 0 {
		t.Fatalf("expected portal_login_tokens deleted, got %d", n)
	}
	if n := crmCount(t, firm, "select count(*) from portal_sessions where contact_id = ? and revoked_at is null", contactID); n != 0 {
		t.Fatalf("expected portal_sessions revoked, got %d", n)
	}
}

func assertPortalResetAfterReassign(t testing.TB, firm *tests.Firm, caseID, pubID, clientBID int64) {
	t.Helper()
	reloaded, err := model.Query[models.LegalCase]().WhereEq("id", caseID).First(firm.Client.Context())
	if err != nil || reloaded.ContactID == nil || *reloaded.ContactID != clientBID || reloaded.PortalEnabled || reloaded.PortalStatusSummary != nil {
		t.Fatalf("expected portal reset on contact_id change, got %+v err=%v", reloaded, err)
	}
	reloadedPub, err := model.Query[models.Publication]().WhereEq("id", pubID).First(firm.Client.Context())
	if err != nil || reloadedPub.PortalVisible || reloadedPub.PortalSummary != nil {
		t.Fatalf("expected publication portal visibility reset, got %+v err=%v", reloadedPub, err)
	}
}
