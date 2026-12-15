package feature_test

import (
	"context"
	"encoding/json"
	"fmt"
	"net/url"
	"sync"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestDuplicateFormPreservesResponseAndStoresEvidence(t *testing.T) {
	t.Parallel()
	firm, site := newDedupeSite(t)
	first := submitContactForm(firm, site, "dedupe@example.test", "11999876543", "0")
	first.AssertRedirectBackWithoutErrors()
	victim := contactByEmail(t, firm, "dedupe@example.test")
	dup := submitContactForm(firm, site, "DEDUPE@example.test", "11988765432", "1")
	dup.AssertRedirectBackWithoutErrors()
	assertPublicResponsesEqual(t, first, dup)
	second := contactByEmail(t, firm, "DEDUPE@example.test")
	if second.ID == victim.ID {
		t.Fatal("expected duplicate unverified submission to create separate contact")
	}
	assertVictimUntouchedAndConsentSealed(t, firm, victim.ID, second.ID)
}

func assertVictimUntouchedAndConsentSealed(t *testing.T, firm *tests.Firm, victimID, secondID int64) {
	t.Helper()
	ctx := firm.Client.Context()
	firm.Client.AssertDatabaseHas("contacts", db.Values{"id": victimID, "phone": "11999876543"})
	if n := dedupeCount(t, ctx, "SELECT count(*) FROM contact_interactions WHERE firm_id = ? AND contact_id = ?", firm.Model.ID, victimID); n != 0 {
		t.Fatalf("victim interactions = %d", n)
	}
	if n := dedupeCount(t, ctx, "SELECT count(*) FROM contact_consents WHERE firm_id = ? AND contact_id = ?", firm.Model.ID, victimID); n != 0 {
		t.Fatalf("victim consents = %d", n)
	}
	assertSealedConsentsFor(t, firm, secondID)
	firm.Client.AssertDatabaseHas("channel_capture_entries", db.Values{
		"firm_id": firm.Model.ID, "contact_id": secondID, "channel": "website_form", "potential_duplicate": true,
	})
}

func assertSealedConsentsFor(t *testing.T, firm *tests.Firm, contactID int64) {
	t.Helper()
	ctx := firm.Client.Context()
	enc, _ := crypt.From(ctx)
	for _, purpose := range []string{"newsletter", "service_sensitive_data"} {
		assertOneSealedConsent(t, ctx, enc, firm.Model.ID, contactID, purpose)
	}
}

func assertOneSealedConsent(t *testing.T, ctx context.Context, enc *crypt.Encrypter, firmID, contactID int64, purpose string) {
	t.Helper()
	row, err := db.SelectOne[struct {
		IP    string `db:"ip_address"`
		Agent string `db:"user_agent"`
		Hash  string `db:"text_hash"`
	}](ctx, `SELECT ip_address, user_agent, text_hash FROM contact_consents
		WHERE firm_id = ? AND contact_id = ? AND purpose = ? AND text_version = '2026-12-04.v1' AND status = 'active' AND recorded_at IS NOT NULL`,
		firmID, contactID, purpose)
	if err != nil {
		t.Fatal(err)
	}
	if ip, _ := enc.DecryptString(row.IP); ip != "192.0.2.42" {
		t.Fatalf("ip=%q", ip)
	}
	if ua, _ := enc.DecryptString(row.Agent); ua != "CRM integration test" || len(row.Hash) != 64 {
		t.Fatalf("ua=%q hash=%q", ua, row.Hash)
	}
}

func TestChatbotMatchesPhoneAndEmailWinsOverPhone(t *testing.T) {
	t.Parallel()
	firm, site := newDedupeSite(t)
	admin := firm.Admin()
	submitContactForm(firm, site, "phone@example.test", "11999876543", "0").AssertRedirectBackWithoutErrors()
	submitContactForm(firm, site, "email@example.test", "11988765432", "0").AssertRedirectBackWithoutErrors()
	byPhone, byEmail := contactByEmail(t, firm, "phone@example.test"), contactByEmail(t, firm, "email@example.test")
	submitChatbotLead(firm, site)
	flagged := contactByEmail(t, firm, "new@example.test")
	firm.Client.AssertDatabaseHas("channel_capture_entries", db.Values{"firm_id": firm.Model.ID, "contact_id": flagged.ID, "channel": "website_chatbot", "potential_duplicate": true})
	if n := dedupeCount(t, firm.Client.Context(), "SELECT count(*) FROM contact_interactions WHERE firm_id = ? AND contact_id = ?", firm.Model.ID, byPhone.ID); n != 0 {
		t.Fatalf("expected 0 interactions on phone contact, got %d", n)
	}
	captureManualEmailWinsOverPhone(t, firm, admin.User.ID, byEmail.ID)
}

func submitChatbotLead(firm *tests.Firm, site string) {
	firm.Client.From(site+"/").WithoutRedirects().Post(site+"/chatbot/leads", url.Values{
		"name": {"Contato Teste"}, "email": {"new@example.test"}, "phone": {"+55 (11) 99987-6543"},
		"subject": {"Contrato"}, "description": {"Solicitação de revisão."}, "privacy_acknowledged": {"1"},
	}).AssertRedirectBackWithoutErrors()
}

func captureManualEmailWinsOverPhone(t *testing.T, firm *tests.Firm, actorID, byEmailID int64) {
	t.Helper()
	_, err := crmcapture.Capture(firm.Client.Context(), firm.Model.ID, crmcapture.Manual,
		crmcapture.Sender{Name: "Contato Teste", Email: "email@example.test", EmailVerified: true, Phone: "+55 (11) 99987-6543", PhoneVerified: true},
		crmcapture.Payload{ActorUserID: &actorID})
	if err != nil {
		t.Fatal(err)
	}
	firm.Client.AssertDatabaseHas("contact_interactions", db.Values{"firm_id": firm.Model.ID, "contact_id": byEmailID, "channel": "manual"})
}

func TestMatchingIsTenantScopedAndExcludesIneligibleContacts(t *testing.T) {
	t.Parallel()
	firm, other := tests.TwoFirms(t)
	services.From(firm.Client.Context()).SiteCapturer = crmcapture.SiteCapturer{}
	siteA, siteB := firm.PublishedSite(), other.PublishedSite()
	email, phone := "eligibility@example.test", "11999876543"
	submitContactForm(firm, siteA, email, phone, "0").AssertRedirectBackWithoutErrors()
	first := contactByEmail(t, firm, email)
	submitContactForm(other, siteB, email, phone, "0").AssertRedirectBackWithoutErrors()
	_ = contactByEmail(t, other, email)

	mustExecDedupe(t, firm.Client.Context(), "UPDATE contacts SET contact_type = 'client' WHERE firm_id = ? AND id = ?", firm.Model.ID, first.ID)
	submitContactForm(firm, siteA, email, phone, "0").AssertRedirectBackWithoutErrors()
	second, _ := db.SelectOne[int64](firm.Client.Context(), "SELECT max(id) FROM contacts WHERE firm_id = ? AND email = ?", firm.Model.ID, email)
	if second <= first.ID {
		t.Fatalf("expected second > first (%d <= %d)", second, first.ID)
	}
	assertAnonymizedAndLostExcluded(t, firm, siteA, email, phone, second)
}

func assertAnonymizedAndLostExcluded(t *testing.T, firm *tests.Firm, site, email, phone string, second int64) {
	t.Helper()
	ctx := firm.Client.Context()
	mustExecDedupe(t, ctx, "UPDATE contacts SET anonymized_at = now() WHERE firm_id = ? AND id = ?", firm.Model.ID, second)
	submitContactForm(firm, site, email, phone, "0").AssertRedirectBackWithoutErrors()
	third, _ := db.SelectOne[int64](ctx, "SELECT max(id) FROM contacts WHERE firm_id = ? AND email = ?", firm.Model.ID, email)
	if third <= second {
		t.Fatalf("expected third > second (%d <= %d)", third, second)
	}
	mustExecDedupe(t, ctx, `UPDATE opportunities SET status = 'lost', lost_at = now(), loss_reason = 'preco',
		stage_id = (SELECT id FROM funnel_stages WHERE firm_id = ? AND kind = 'lost') WHERE firm_id = ? AND contact_id = ?`, firm.Model.ID, firm.Model.ID, third)
	submitContactFormFrom(firm.Client, site, "192.0.2.43", email, phone, "0").AssertRedirectBackWithoutErrors()
	if n := dedupeCount(t, ctx, "SELECT count(*) FROM contacts WHERE firm_id = ? AND email = ?", firm.Model.ID, email); n != 4 {
		t.Fatalf("contacts count = %d, want 4", n)
	}
}

func TestSimultaneousSubmissionsCreateOneLead(t *testing.T) {
	client := tests.New(t)
	ctx := db.Outside(client.Context())
	firm := models.Firm{Name: "Concorrência Dedupe", Slug: "concorrencia-dedupe"}
	if err := model.Create(ctx, &firm); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { cleanupDedupeFirm(t, context.WithoutCancel(ctx), firm.ID) })
	runConcurrentCaptures(t, ctx, firm.ID)
	if n := dedupeCount(t, ctx, "SELECT count(*) FROM contacts WHERE firm_id = ? AND email = 'parallel@example.test'", firm.ID); n != 2 {
		t.Fatalf("contacts = %d, want 2", n)
	}
	if n := dedupeCount(t, ctx, "SELECT count(*) FROM channel_capture_entries WHERE firm_id = ? AND potential_duplicate = TRUE", firm.ID); n != 1 {
		t.Fatalf("potential_duplicate = %d, want 1", n)
	}
}

func runConcurrentCaptures(t *testing.T, ctx context.Context, firmID int64) {
	t.Helper()
	var wg sync.WaitGroup
	errs := make([]error, 2)
	for i := range 2 {
		wg.Go(func() {
			_, errs[i] = crmcapture.Capture(db.Concurrent(ctx), firmID, crmcapture.WebsiteForm,
				crmcapture.Sender{Name: "Contato Teste", Email: "parallel@example.test", Phone: "11999876543"},
				crmcapture.Payload{EntryPoint: "contact_form", PrivacyAcknowledged: true, NeedsHumanReply: true})
		})
	}
	wg.Wait()
	for _, err := range errs {
		if err != nil {
			t.Fatal(err)
		}
	}
}

func cleanupDedupeFirm(t *testing.T, ctx context.Context, firmID int64) {
	t.Helper()
	_ = db.Transaction(ctx, func(ctx context.Context) error {
		for _, q := range []string{
			"DELETE FROM channel_capture_entries WHERE firm_id = ?",
			"DELETE FROM follow_ups WHERE firm_id = ?",
			"DELETE FROM opportunities WHERE firm_id = ?",
			"DELETE FROM contacts WHERE firm_id = ?",
			"DELETE FROM firms WHERE id = ?",
		} {
			if _, err := db.Exec(ctx, q, firmID); err != nil {
				return err
			}
		}
		return nil
	})
}

func TestMergeMovesEvidencePreservesTargetAndKeepsOldestSeries(t *testing.T) {
	t.Parallel()
	firm, site := newDedupeSite(t)
	admin := firm.Admin()
	submitContactForm(firm, site, "target@example.test", "11999876543", "0").AssertRedirectBackWithoutErrors()
	submitContactForm(firm, site, "source@example.test", "11988765432", "1").AssertRedirectBackWithoutErrors()
	target, source := contactByEmail(t, firm, "target@example.test").ID, contactByEmail(t, firm, "source@example.test").ID
	seedMergeSourceEvidence(t, firm, admin.User.ID, source, target)

	mergeContact(admin, source, target).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", target))
	assertMergedEvidenceAndFollowUps(t, firm, source, target)
}

func seedMergeSourceEvidence(t *testing.T, firm *tests.Firm, adminID, source, target int64) {
	t.Helper()
	ctx := firm.Client.Context()
	mustExecDedupe(t, ctx, "UPDATE contacts SET phone = NULL WHERE firm_id = ? AND id = ?", firm.Model.ID, target)
	mustExecDedupe(t, ctx, "UPDATE opportunities SET created_at = '2026-01-01' WHERE firm_id = ? AND contact_id = ?", firm.Model.ID, target)
	enc, _ := crypt.From(ctx)
	ct := enc.EncryptString("Resumo de teste")
	mustExecDedupe(t, ctx, `INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
		VALUES (?, ?, ?, 'nota', 'interna', now(), ?)`, firm.Model.ID, source, adminID, ct)
	for _, stmt := range []string{
		"UPDATE contact_interactions SET contact_id = ? WHERE firm_id = ? AND contact_id = ?",
		"UPDATE contact_consents SET contact_id = ? WHERE firm_id = ? AND contact_id = ?",
	} {
		err := db.Transaction(ctx, func(ctx context.Context) error { _, e := db.Exec(ctx, stmt, target, firm.Model.ID, source); return e })
		if err == nil {
			t.Fatalf("expected append-only refusal on %s", stmt)
		}
	}
}

func assertMergedEvidenceAndFollowUps(t *testing.T, firm *tests.Firm, source, target int64) {
	t.Helper()
	ctx := firm.Client.Context()
	firm.Client.AssertDatabaseMissing("contacts", db.Values{"firm_id": firm.Model.ID, "id": source})
	firm.Client.AssertDatabaseHas("contacts", db.Values{"firm_id": firm.Model.ID, "id": target, "email": "target@example.test", "phone": "11988765432"})
	if activeNewsletterGrant(t, firm, target, "source@example.test") == nil || activeNewsletterGrant(t, firm, target, "target@example.test") != nil {
		t.Fatal("newsletter consent grants did not relocate properly")
	}
	cancelled := dedupeCount(t, ctx, "SELECT count(*) FROM follow_ups WHERE firm_id = ? AND contact_id = ? AND status = 'cancelled' AND cancel_reason = 'merged'", firm.Model.ID, target)
	pending := dedupeCount(t, ctx, "SELECT count(*) FROM follow_ups WHERE firm_id = ? AND contact_id = ? AND status = 'pending'", firm.Model.ID, target)
	if cancelled != 3 || pending != 3 {
		t.Fatalf("follow_ups cancelled=%d pending=%d, want 3 and 3", cancelled, pending)
	}
	assertMergeActivityMetadata(t, ctx, firm.Model.ID, source, target)
}

func assertMergeActivityMetadata(t *testing.T, ctx context.Context, firmID, source, target int64) {
	t.Helper()
	raw, err := db.SelectOne[string](ctx, `SELECT metadata::text FROM activity_log WHERE firm_id = ? AND action = 'crm.contact.merged' AND subject_id = ?`, firmID, target)
	if err != nil {
		t.Fatal(err)
	}
	var got struct {
		Source int64            `json:"source_contact_id"`
		Target int64            `json:"target_contact_id"`
		Moved  map[string]int64 `json:"moved"`
	}
	if err := json.Unmarshal([]byte(raw), &got); err != nil || got.Source != source || got.Target != target {
		t.Fatalf("metadata=%s err=%v", raw, err)
	}
	for k, v := range map[string]int64{"opportunities": 1, "interactions": 1, "consents": 2, "follow_ups": 3, "channel_capture_entries": 1} {
		if got.Moved[k] != v {
			t.Fatalf("moved[%s]=%d want %d (all=%v)", k, got.Moved[k], v, got.Moved)
		}
	}
}

func TestMergeChecksFirmRoleAndClientDirection(t *testing.T) {
	t.Parallel()
	firm, other := tests.TwoFirms(t)
	source := firm.Contact(func(c *models.Contact) { c.ContactType = models.ContactClient })
	target := firm.Contact()
	foreign := other.Contact(func(c *models.Contact) { c.Name = "Busca Exata" })
	admin, staff, sup := firm.Admin(), firm.Staff(), firm.Supervised()

	tests.AssertForbidden(t, mergeContact(staff, source.ID, target.ID))
	tests.AssertForbidden(t, mergeContact(sup, source.ID, target.ID))
	tests.AssertNotFound(t, mergeContact(admin, foreign.ID, target.ID), mergeContact(admin, foreign.ID+99999, target.ID))
	tests.AssertNotFound(t, mergeContact(admin, source.ID, foreign.ID), mergeContact(admin, source.ID, foreign.ID+99999))
	tests.AssertValidation422(t, mergeContact(admin, source.ID, target.ID), "target_contact_id")
	tests.AssertValidation422(t, mergeContact(admin, target.ID, target.ID), "target_contact_id")
	assertMergeTargetsSearchAndAnonymized(t, firm, admin, target.ID)
}

func assertMergeTargetsSearchAndAnonymized(t *testing.T, firm *tests.Firm, admin *tests.Member, targetID int64) {
	t.Helper()
	local := firm.Contact(func(c *models.Contact) { c.Name = "Busca Exata" })
	res := tests.JSON(admin.Client()).GetJSON(fmt.Sprintf("/erp/crm/contatos/%d/destinos?q=Busca", targetID)).AssertOK()
	res.AssertJSONPath("0.id", local.ID).AssertJSONCount("", 1)
	mustExecDedupe(t, firm.Client.Context(), "UPDATE contacts SET anonymized_at = now() WHERE firm_id = ? AND id = ?", firm.Model.ID, local.ID)
	tests.AssertValidation422(t, mergeContact(admin, local.ID, targetID), "target_contact_id")
	tests.AssertValidation422(t, mergeContact(admin, targetID, local.ID), "target_contact_id")
}

func TestMergeRefusesFinanceRecordsAndNamesTheBlockingKind(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	source := firm.Contact(func(c *models.Contact) { c.ContactType = models.ContactClient; c.Name = "Contato com fatura" })
	target := firm.Contact(func(c *models.Contact) { c.ContactType = models.ContactClient; c.Name = "Cliente destino" })
	mustExecDedupe(t, firm.Client.Context(), `INSERT INTO invoices (firm_id, client_contact_id, competence_month, created_by) VALUES (?, ?, '2027-01-01', ?)`,
		firm.Model.ID, source.ID, admin.Membership.ID)

	res := mergeContact(admin, source.ID, target.ID)
	tests.AssertValidation422(t, res, "target_contact_id")
	assertContainsText(t, res.Body, "faturas")
	firm.Client.AssertDatabaseHas("contacts", db.Values{"firm_id": firm.Model.ID, "id": source.ID})
}

func TestMergeRefusesCaseFeeAgreementsAndNamesTheBlockingKind(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	source := firm.Contact(func(c *models.Contact) { c.ContactType = models.ContactClient; c.Name = "Contato com acordo" })
	target := firm.Contact(func(c *models.Contact) { c.ContactType = models.ContactClient; c.Name = "Cliente destino do acordo" })
	c := firm.Case(func(lc *models.LegalCase) { lc.ContactID = &source.ID; lc.Title = "Caso com acordo de honorários" })
	mustExecDedupe(t, firm.Client.Context(), `INSERT INTO case_fee_agreements
		(firm_id, legal_case_id, client_contact_id, version, fee_kind, amount_cents, effective_on, created_by)
		VALUES (?, ?, ?, 1, 'contratual_fixo', 100000, '2027-01-10', ?)`,
		firm.Model.ID, c.ID, source.ID, admin.Membership.ID)

	res := mergeContact(admin, source.ID, target.ID)
	tests.AssertValidation422(t, res, "target_contact_id")
	assertContainsText(t, res.Body, "acordos de honorários")
	firm.Client.AssertDatabaseHas("contacts", db.Values{"firm_id": firm.Model.ID, "id": source.ID})
}

func TestPhoneMatchRecordsConsentForSubmittedEmail(t *testing.T) {
	t.Parallel()
	firm, site := newDedupeSite(t)
	admin, phone := firm.Admin(), "11999876543"
	submitContactForm(firm, site, "old@example.test", phone, "0").AssertRedirectBackWithoutErrors()
	oldID := contactByEmail(t, firm, "old@example.test").ID
	submitContactForm(firm, site, "NEW@example.test", phone, "1").AssertRedirectBackWithoutErrors()
	newID := contactByEmail(t, firm, "NEW@example.test").ID
	if newID == oldID || activeNewsletterGrant(t, firm, oldID, "old@example.test") != nil || activeNewsletterGrant(t, firm, oldID, "new@example.test") != nil {
		t.Fatal("unexpected grant on old contact")
	}
	if activeNewsletterGrant(t, firm, newID, "new@example.test") == nil {
		t.Fatal("expected active grant on new@example.test")
	}
	admin.Client().WithoutRedirects().DeleteJSON(fmt.Sprintf("/erp/crm/contacts/%d/consents/newsletter", newID)).
		AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", newID))
	if activeNewsletterGrant(t, firm, newID, "new@example.test") != nil {
		t.Fatal("expected grant revoked")
	}
}

func TestWonOpportunityExcludesALeadWithAnOpenOpportunity(t *testing.T) {
	t.Parallel()
	firm, site := newDedupeSite(t)
	email, phone := "won@example.test", "11999876543"
	submitContactForm(firm, site, email, phone, "0").AssertRedirectBackWithoutErrors()
	id := contactByEmail(t, firm, email).ID
	mustExecDedupe(t, firm.Client.Context(), `INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, won_at)
		SELECT ?, ?, 'Atendimento concluído', id, 'won', now() FROM funnel_stages WHERE firm_id = ? AND kind = 'won'`,
		firm.Model.ID, id, firm.Model.ID)
	submitContactForm(firm, site, email, phone, "0").AssertRedirectBackWithoutErrors()
	if n := dedupeCount(t, firm.Client.Context(), "SELECT count(*) FROM contacts WHERE firm_id = ? AND email = ?", firm.Model.ID, email); n != 2 {
		t.Fatalf("contacts = %d, want 2", n)
	}
}

func TestMergeMovesWhatsappThreadsMessagesPortalAccessAndCaptureEntries(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t)
	admin := firm.Admin()
	source := firm.Contact(func(c *models.Contact) { c.Name = "Origem WhatsApp"; p := "11912340001"; c.Phone = &p })
	target := firm.Contact(func(c *models.Contact) { c.Name = "Destino Principal"; p := "11912340002"; c.Phone = &p })
	ids := seedWhatsappPortalAndCapture(t, firm, source.ID)

	mergeContact(admin, source.ID, target.ID).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", target.ID))
	assertWhatsappPortalAndCaptureMoved(t, firm, source.ID, target.ID, ids)
}

func seedWhatsappPortalAndCapture(t *testing.T, firm *tests.Firm, sourceID int64) [4]int64 {
	t.Helper()
	ctx := firm.Client.Context()
	tid, _ := db.SelectOne[int64](ctx, `INSERT INTO whatsapp_threads (firm_id, contact_id, phone_hash, phone_encrypted)
		VALUES (?, ?, 'merge-phone-hash', '+5511912340001') RETURNING id`, firm.Model.ID, sourceID)
	mid, _ := db.SelectOne[int64](ctx, `INSERT INTO whatsapp_messages (firm_id, thread_id, contact_id, direction, message_type, sender_kind, body_encrypted, event_timestamp)
		VALUES (?, ?, ?, 'inbound', 'text', 'contact', 'Olá', now()) RETURNING id`, firm.Model.ID, tid, sourceID)
	pid, _ := db.SelectOne[int64](ctx, `INSERT INTO portal_accesses (firm_id, contact_id, status, legal_basis)
		VALUES (?, ?, 'ativo', 'lgpd_7_v') RETURNING id`, firm.Model.ID, sourceID)
	eid, _ := db.SelectOne[int64](ctx, `INSERT INTO channel_capture_entries (firm_id, channel, contact_id, status, potential_duplicate, needs_human_reply, duplicate_candidate_ids, captured_at)
		VALUES (?, 'whatsapp', ?, 'pending', false, true, '[]'::jsonb, now()) RETURNING id`, firm.Model.ID, sourceID)

	return [4]int64{tid, mid, pid, eid}
}

func assertWhatsappPortalAndCaptureMoved(t *testing.T, firm *tests.Firm, sourceID, targetID int64, ids [4]int64) {
	t.Helper()
	firm.Client.AssertDatabaseMissing("contacts", db.Values{"firm_id": firm.Model.ID, "id": sourceID})
	firm.Client.AssertDatabaseHas("whatsapp_threads", db.Values{"id": ids[0], "firm_id": firm.Model.ID, "contact_id": targetID})
	firm.Client.AssertDatabaseHas("whatsapp_messages", db.Values{"id": ids[1], "firm_id": firm.Model.ID, "contact_id": targetID})
	firm.Client.AssertDatabaseHas("portal_accesses", db.Values{"id": ids[2], "firm_id": firm.Model.ID, "contact_id": targetID})
	firm.Client.AssertDatabaseHas("channel_capture_entries", db.Values{"id": ids[3], "firm_id": firm.Model.ID, "contact_id": targetID})

	source2 := firm.Contact(func(c *models.Contact) { c.Name = "Origem Com Portal" })
	s2Access, _ := db.SelectOne[int64](firm.Client.Context(), `INSERT INTO portal_accesses (firm_id, contact_id, status, legal_basis)
		VALUES (?, ?, 'revogado', 'lgpd_7_v') RETURNING id`, firm.Model.ID, source2.ID)
	mergeContact(firm.Admin(), source2.ID, targetID).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", targetID))
	firm.Client.AssertDatabaseMissing("portal_accesses", db.Values{"id": s2Access})
	firm.Client.AssertDatabaseHas("portal_accesses", db.Values{"id": ids[2], "firm_id": firm.Model.ID, "contact_id": targetID, "status": "ativo"})
}
