package feature_test

import (
	"fmt"
	"net/http"
	"slices"
	"testing"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/services/crmdedupe"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestCapturesAllFiveChannelsAndReportsPerChannel(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	captureFourLeadChannels(t, firm)
	portalClient := firm.Contact(func(c *models.Contact) {
		c.ContactType, c.Status, c.Source, c.Name = models.ContactClient, "converted", models.SourceClientPortal, "Portal Client"
		email := "portal@example.test"
		c.Email = &email
	})
	portal := mustCapture(t, firm, crmcapture.ClientPortal, crmcapture.Sender{ContactID: &portalClient.ID, Name: portalClient.Name, Email: "portal@example.test", EmailVerified: true},
		crmcapture.Payload{EntryPoint: "portal_request:99", ExternalID: "portal_upload:99:1", NeedsHumanReply: true})
	if portal.CreatedContact || portal.MatchedBy == nil || *portal.MatchedBy != crmcapture.ByContactID || portal.InteractionID == nil {
		t.Fatalf("unexpected portal outcome: %+v", portal)
	}
	assertChannelsReported(t, firm, "manual", "website_form", "website_chatbot", "whatsapp")
}

func TestMatchesByEmailPhoneDocumentAndNeverByNameAlone(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	first := mustCapture(t, firm, crmcapture.WebsiteForm, crmcapture.Sender{Name: "Maria Silva", Email: "maria@example.test", EmailVerified: true, Phone: "11977776666", Document: "123.456.789-01"},
		crmcapture.Payload{PrivacyAcknowledged: true})
	if nameOnly := mustCapture(t, firm, crmcapture.WebsiteForm, crmcapture.Sender{Name: "Maria Silva"}, crmcapture.Payload{PrivacyAcknowledged: true}); !nameOnly.CreatedContact || nameOnly.ContactID == first.ContactID {
		t.Fatalf("name-only must create separate contact, got %+v", nameOnly)
	}
	assertIdentifierMatches(t, firm, first.ContactID)
}

func TestAmbiguousMatchFlagsPotentialDuplicateWithoutAutoMerge(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	c1 := firm.Contact(func(c *models.Contact) { e := "dup@example.test"; c.Name, c.Email = "Duplicado Um", &e })
	c2 := firm.Contact(func(c *models.Contact) { e := "dup@example.test"; c.Name, c.Email = "Duplicado Dois", &e })
	out := mustCapture(t, firm, crmcapture.Whatsapp, crmcapture.Sender{Email: "dup@example.test", EmailVerified: true}, crmcapture.Payload{ExternalID: "wamid.ambig"})
	if out.CreatedContact || !out.PotentialDuplicate || len(out.DuplicateCandidateIDs) != 2 || !slices.Contains(out.DuplicateCandidateIDs, c1.ID) || !slices.Contains(out.DuplicateCandidateIDs, c2.ID) {
		t.Fatalf("expected duplicate flag for both contacts, got %+v", out)
	}
	if err := crmdedupe.Merge(firm.Client.Context(), firm.Admin().User.ID, firm.Model.ID, c1.ID, c2.ID); err != nil {
		t.Fatal(err)
	}
	if entry := findCaptureEntry(t, firm, out.EntryID); entry.PotentialDuplicate || entry.ContactID != c2.ID {
		t.Fatalf("expected cleared duplicate on target %d, got %+v", c2.ID, entry)
	}
}

func TestWhatsappOptInAndCrossChannelOptOutAreHonored(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()
	inbound := mustCapture(t, firm, crmcapture.Whatsapp, crmcapture.Sender{Name: "Opt Lead", Phone: "11966665555"}, crmcapture.Payload{ExternalID: "wamid.no-auto-optin"})
	if inbound.ConsentState.WhatsappMessaging != nil {
		t.Fatalf("inbound WA must not auto opt-in")
	}
	insertWhatsappThread(t, firm, inbound.ContactID, "hash-opt", "5511966665555")
	assertWhatsappOptInAndOut(t, firm, ctx, inbound.ContactID)
}

func TestIdempotencyAndHourlyCapAreEnforcedAtomically(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	s := crmcapture.Sender{Name: "Idemp Lead", Phone: "11955554444", PhoneVerified: true}
	first := mustCapture(t, firm, crmcapture.Whatsapp, s, crmcapture.Payload{ExternalID: "wamid.idemp.1", HourlyContactCap: 2})
	replay := mustCapture(t, firm, crmcapture.Whatsapp, s, crmcapture.Payload{ExternalID: "wamid.idemp.1", HourlyContactCap: 2})
	if replay.CreatedContact || replay.EntryID != first.EntryID || replay.ContactID != first.ContactID {
		t.Fatalf("replay mismatch: first=%+v replay=%+v", first, replay)
	}
	assertHourlyCapEnforcement(t, firm, s)
}

func TestUnverifiedPublicSubmissionNeverAttachesOrForgesConsent(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	services.From(firm.Client.Context()).SiteCapturer = crmcapture.SiteCapturer{}
	site := firm.PublishedSite()
	first := submitPublicContato(t, firm, site, "192.0.2.10", "Vitima", "Original", "vitima@example.test", "11999112233", "0")
	second := submitPublicContato(t, firm, site, "192.0.2.11", "Atacante", "Anonimo", "vitima@example.test", "11900001111", "1")
	if first != second {
		t.Fatalf("status mismatch: %d vs %d", first, second)
	}
	assertVictimUntouchedAndFlagged(t, firm, "vitima@example.test")
}

func TestMergeWithInteractionIdAndInteractionDeletionPreserveCaptureEntries(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin().User.ID
	waSender := crmcapture.Sender{Name: "Origem WA", Phone: "11944443333", PhoneVerified: true}
	src := mustCapture(t, firm, crmcapture.Whatsapp, waSender, crmcapture.Payload{ExternalID: "wamid.merge.1"})
	srcIx := mustCapture(t, firm, crmcapture.Whatsapp, waSender, crmcapture.Payload{ExternalID: "wamid.merge.2", Description: "Segunda"})
	if srcIx.InteractionID == nil {
		t.Fatalf("expected interaction_id on second capture")
	}
	dst := mustCapture(t, firm, crmcapture.Manual, crmcapture.Sender{Name: "Destino", Email: "destino@example.test", EmailVerified: true}, crmcapture.Payload{ActorUserID: &admin})
	assertMergeAndInteractionDelete(t, firm, admin, src.ContactID, dst.ContactID, srcIx)
}

func TestInboxPermissionsCrossFirmIsolationAndRevisionGuard(t *testing.T) {
	t.Parallel()

	firm, other := tests.NewFirm(t), tests.NewFirm(t)
	capA := mustCapture(t, firm, crmcapture.WebsiteForm, crmcapture.Sender{Name: "Inbox Lead", Email: "inbox@example.test", EmailVerified: true},
		crmcapture.Payload{EntryPoint: "contact_form", PrivacyAcknowledged: true, NeedsHumanReply: true})
	capB := mustCapture(t, other, crmcapture.WebsiteForm, crmcapture.Sender{Name: "Other Lead", Email: "inbox@example.test", EmailVerified: true},
		crmcapture.Payload{EntryPoint: "contact_form"})
	admin, supervised := firm.Admin(), firm.Supervised()
	firm.Client.ActingAs(&supervised.User).Get("/erp/crm/captura").AssertStatus(http.StatusOK)
	firm.Client.ActingAs(&supervised.User).PostJSON(fmt.Sprintf("/erp/crm/captura/%d/status", capA.EntryID), map[string]any{"status": "handled", "expected_revision": 1}).AssertStatus(http.StatusForbidden)
	firm.Client.ActingAs(&admin.User).PostJSON(fmt.Sprintf("/erp/crm/captura/%d/status", capB.EntryID), map[string]any{"status": "handled", "expected_revision": 1}).AssertStatus(http.StatusNotFound)
	assertInboxAssignStatusAndErasure(t, firm, admin.User.ID, capA)
}

func assertInboxAssignStatusAndErasure(t *testing.T, firm *tests.Firm, adminID int64, capA crmcapture.Outcome) {
	t.Helper()
	adminUser := &models.User{ID: adminID}
	firm.Client.ActingAs(adminUser).PostJSON(fmt.Sprintf("/erp/crm/captura/%d/atribuir", capA.EntryID), map[string]any{"assigned_user_id": adminID, "expected_revision": 1}).AssertRedirect("/erp/crm/captura")
	firm.Client.ActingAs(adminUser).PostJSON(fmt.Sprintf("/erp/crm/captura/%d/status", capA.EntryID), map[string]any{"status": "handled", "expected_revision": 1}).AssertStatus(http.StatusConflict)
	firm.Client.ActingAs(adminUser).PostJSON(fmt.Sprintf("/erp/crm/captura/%d/status", capA.EntryID), map[string]any{"status": "handled", "expected_revision": 2}).AssertRedirect("/erp/crm/captura")
	if updated := findCaptureEntry(t, firm, capA.EntryID); updated.Status != "handled" || updated.HandledByUserID == nil || *updated.HandledByUserID != adminID || updated.Revision != 3 {
		t.Fatalf("unexpected updated entry: %+v", updated)
	}
	if exported, err := crmcapture.ExportForContact(firm.Client.Context(), firm.Model.ID, capA.ContactID); err != nil || len(exported) != 1 {
		t.Fatalf("expected 1 exported entry, got %d err=%v", len(exported), err)
	}
	if _, err := crmretention.RequestErasure(firm.Client.Context(), firm.Model.ID, capA.ContactID, adminID); err != nil {
		t.Fatal(err)
	}
	if n := crmCount(t, firm, "select count(*) from channel_capture_entries where id = ?", capA.EntryID); n != 0 {
		t.Fatalf("expected capture entry erased, got %d", n)
	}
	_ = model.Query[models.ChannelCaptureEntry]()
}
