package feature_test

import (
	"context"
	"net/url"
	"slices"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/services/crmdedupe"
	"github.com/luisfelipeluis49/actaz/services/crmreports"
	"github.com/luisfelipeluis49/actaz/tests"
)

func mustCapture(t testing.TB, firm *tests.Firm, ch crmcapture.Channel, s crmcapture.Sender, p crmcapture.Payload) crmcapture.Outcome {
	t.Helper()

	out, err := crmcapture.Capture(firm.Client.Context(), firm.Model.ID, ch, s, p)
	if err != nil {
		t.Fatal(err)
	}

	return out
}

func assertChannelsReported(t testing.TB, firm *tests.Firm, want ...string) {
	t.Helper()

	ctx := firm.Client.Context()
	f, err := crmreports.ParseFilters(crmreports.RawFilters{}, crmreports.CurrentMonth(ctx))
	if err != nil {
		t.Fatal(err)
	}
	summary, err := crmreports.SummaryFor(ctx, firm.Model.ID, f)
	if err != nil {
		t.Fatal(err)
	}
	assertSummaryChannels(t, summary.ByChannel, want...)
}

func assertSummaryChannels(t testing.TB, rows []crmreports.ChannelRow, want ...string) {
	t.Helper()

	var got []string
	for _, row := range rows {
		if row.Channel != nil {
			got = append(got, *row.Channel)
		}
	}
	for _, ch := range want {
		if !slices.Contains(got, ch) {
			t.Fatalf("expected channel %q in report, got %v", ch, got)
		}
	}
}

func insertWhatsappThread(t testing.TB, firm *tests.Firm, contactID int64, hash, phone string) int64 {
	t.Helper()

	now := date.Now(firm.Client.Context())
	id, err := db.SelectOne[int64](firm.Client.Context(), `INSERT INTO whatsapp_threads
(firm_id, contact_id, phone_hash, phone_encrypted, opted_in_at, window_expires_at, needs_human_attention, created_at, updated_at)
VALUES (?, ?, ?, ?, ?, ?, FALSE, NOW(), NOW()) RETURNING id`,
		firm.Model.ID, contactID, hash, phone, now, now)
	if err != nil {
		t.Fatal(err)
	}

	return id
}

func submitPublicContato(t testing.TB, firm *tests.Firm, site, ip, first, last, email, phone, extraConsent string) int {
	t.Helper()

	resp := firm.Client.From(site+"/contato").WithIP(ip).Post(site+"/contato", url.Values{
		"first_name": {first}, "last_name": {last}, "email": {email}, "phone": {phone},
		"message": {"Mensagem de teste."}, "privacy_acknowledged": {"1"},
		"newsletter": {extraConsent}, "service_sensitive_data": {extraConsent},
		"consent_text_version": {"2026-12-04.v1"},
	}).AssertRedirectBackWithoutErrors()

	return resp.Status
}

func deleteInteractionUnderErasure(t testing.TB, firm *tests.Firm, interactionID int64) {
	t.Helper()

	err := db.Transaction(firm.Client.Context(), func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SET LOCAL actaz.crm_erasure = 'on'"); err != nil {
			return err
		}
		_, err := db.Exec(ctx, "DELETE FROM contact_interactions WHERE firm_id = ? AND id = ?", firm.Model.ID, interactionID)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
}

func findCaptureEntry(t testing.TB, firm *tests.Firm, id int64) models.ChannelCaptureEntry {
	t.Helper()

	e, err := model.Query[models.ChannelCaptureEntry]().WhereEq("firm_id", firm.Model.ID).WhereEq("id", id).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}

	return e
}

func captureFourLeadChannels(t testing.TB, firm *tests.Firm) {
	t.Helper()
	admin := firm.Admin().User.ID
	for _, tc := range []struct {
		ch crmcapture.Channel
		s  crmcapture.Sender
		p  crmcapture.Payload
	}{
		{crmcapture.Manual, crmcapture.Sender{Name: "Manual Lead", Email: "manual@example.test", EmailVerified: true}, crmcapture.Payload{EntryPoint: "staff_triage", ActorUserID: &admin}},
		{crmcapture.WebsiteForm, crmcapture.Sender{Name: "Form Lead", Email: "form@example.test", EmailVerified: true}, crmcapture.Payload{EntryPoint: "contact_form", PrivacyAcknowledged: true}},
		{crmcapture.WebsiteChatbot, crmcapture.Sender{Name: "Chatbot Lead", Email: "chatbot@example.test", EmailVerified: true}, crmcapture.Payload{EntryPoint: "chatbot_lead", PrivacyAcknowledged: true}},
		{crmcapture.Whatsapp, crmcapture.Sender{Name: "WhatsApp Lead", Phone: "11988887777"}, crmcapture.Payload{EntryPoint: "whatsapp_thread:1", ExternalID: "wamid.ch5", NeedsHumanReply: true}},
	} {
		if out := mustCapture(t, firm, tc.ch, tc.s, tc.p); !out.CreatedContact {
			t.Fatalf("expected contact creation for %s", tc.ch)
		}
	}
}

func assertIdentifierMatches(t testing.TB, firm *tests.Firm, wantID int64) {
	t.Helper()
	admin := firm.Admin().User.ID
	byDoc := mustCapture(t, firm, crmcapture.Manual, crmcapture.Sender{Name: "Outra Pessoa", Document: "12345678901"}, crmcapture.Payload{ActorUserID: &admin})
	if byDoc.CreatedContact || byDoc.ContactID != wantID || *byDoc.MatchedBy != crmcapture.ByDocument {
		t.Fatalf("expected match by document, got %+v", byDoc)
	}
	byPhone := mustCapture(t, firm, crmcapture.Whatsapp, crmcapture.Sender{Phone: "+55 (11) 97777-6666", PhoneVerified: true}, crmcapture.Payload{ExternalID: "wamid.phone"})
	if byPhone.CreatedContact || byPhone.ContactID != wantID || *byPhone.MatchedBy != crmcapture.ByPhone {
		t.Fatalf("expected match by phone, got %+v", byPhone)
	}
	byEmail := mustCapture(t, firm, crmcapture.Manual, crmcapture.Sender{Email: "MARIA@example.test", EmailVerified: true}, crmcapture.Payload{ActorUserID: &admin})
	if byEmail.CreatedContact || byEmail.ContactID != wantID || *byEmail.MatchedBy != crmcapture.ByEmail {
		t.Fatalf("expected match by email, got %+v", byEmail)
	}
}

func assertWhatsappOptInAndOut(t testing.TB, firm *tests.Firm, ctx context.Context, contactID int64) {
	t.Helper()
	if err := crmcapture.MirrorWhatsappOptIn(ctx, firm.Model.ID, contactID, "whatsapp", nil); err != nil {
		t.Fatal(err)
	}
	if n := crmCount(t, firm, "select count(*) from contact_consents where firm_id = ? and contact_id = ? and purpose = 'whatsapp_messaging' and status = 'active'", firm.Model.ID, contactID); n != 1 {
		t.Fatalf("expected active whatsapp_messaging consent, got %d", n)
	}
	if err := crmcapture.MirrorWhatsappOptOut(ctx, firm.Model.ID, contactID, "whatsapp", nil); err != nil {
		t.Fatal(err)
	}
	if out, err := crmcapture.IsWhatsappOptedOut(ctx, firm.Model.ID, contactID); err != nil || !out {
		t.Fatalf("expected IsWhatsappOptedOut=true, got %v err=%v", out, err)
	}
}

func assertHourlyCapEnforcement(t testing.TB, firm *tests.Firm, s crmcapture.Sender) {
	t.Helper()
	if second := mustCapture(t, firm, crmcapture.Whatsapp, s, crmcapture.Payload{ExternalID: "wamid.cap.2", HourlyContactCap: 2}); second.DroppedByCap {
		t.Fatalf("second under cap=2 should pass")
	}
	if third := mustCapture(t, firm, crmcapture.Whatsapp, s, crmcapture.Payload{ExternalID: "wamid.cap.3", HourlyContactCap: 2}); !third.DroppedByCap || third.CreatedContact || third.EntryID != 0 {
		t.Fatalf("third should drop silently, got %+v", third)
	}
	if clean := mustCapture(t, firm, crmcapture.WebsiteForm, crmcapture.Sender{Name: "Clean", Email: "clean@example.test", IPAddress: "198.51.100.77"},
		crmcapture.Payload{HourlyContactCap: 2, PrivacyAcknowledged: true}); clean.DroppedByCap || !clean.CreatedContact {
		t.Fatalf("clean IP should not be blocked: %+v", clean)
	}
	if zero := mustCapture(t, firm, crmcapture.WebsiteForm, crmcapture.Sender{Name: "Zero", Email: "zero@example.test", IPAddress: "198.51.100.99"},
		crmcapture.Payload{HourlyContactCap: -1, PrivacyAcknowledged: true}); !zero.DroppedByCap || zero.CreatedContact {
		t.Fatalf("negative cap should drop: %+v", zero)
	}
}

func assertVictimUntouchedAndFlagged(t testing.TB, firm *tests.Firm, email string) {
	t.Helper()
	contacts, err := model.Query[models.Contact]().WhereEq("firm_id", firm.Model.ID).WhereEq("email", email).OrderBy("id").Get(firm.Client.Context())
	if err != nil || len(contacts) != 2 {
		t.Fatalf("expected 2 contacts, got %d err=%v", len(contacts), err)
	}
	if n := crmCount(t, firm, "select count(*) from contact_interactions where firm_id = ? and contact_id = ?", firm.Model.ID, contacts[0].ID); n != 0 {
		t.Fatalf("victim interactions touched: %d", n)
	}
	if n := crmCount(t, firm, "select count(*) from contact_consents where firm_id = ? and contact_id = ?", firm.Model.ID, contacts[0].ID); n != 0 {
		t.Fatalf("victim consents touched: %d", n)
	}
	entry, err := model.Query[models.ChannelCaptureEntry]().WhereEq("firm_id", firm.Model.ID).WhereEq("contact_id", contacts[1].ID).First(firm.Client.Context())
	if err != nil || !entry.PotentialDuplicate || !slices.Equal(entry.DuplicateCandidateID.V, []int64{contacts[0].ID}) {
		t.Fatalf("expected duplicate flag on second contact, got %+v err=%v", entry, err)
	}
}

func assertMergeAndInteractionDelete(t testing.TB, firm *tests.Firm, adminID, srcID, dstID int64, srcIx crmcapture.Outcome) {
	t.Helper()
	if err := crmdedupe.Merge(firm.Client.Context(), adminID, firm.Model.ID, srcID, dstID); err != nil {
		t.Fatal(err)
	}
	moved := findCaptureEntry(t, firm, srcIx.EntryID)
	if moved.ContactID != dstID || moved.InteractionID == nil || *moved.InteractionID != *srcIx.InteractionID {
		t.Fatalf("moved entry mismatch: %+v", moved)
	}
	deleteInteractionUnderErasure(t, firm, *srcIx.InteractionID)
	after := findCaptureEntry(t, firm, srcIx.EntryID)
	if after.FirmID != firm.Model.ID || after.ContactID != dstID || after.InteractionID != nil {
		t.Fatalf("after interaction delete mismatch: %+v", after)
	}
}
