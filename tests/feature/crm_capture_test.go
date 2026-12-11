package feature_test

import (
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/support/consent"
	"github.com/luisfelipeluis49/actaz/tests"
)

func crmCount(t testing.TB, firm *tests.Firm, query string, args ...any) int64 {
	t.Helper()

	n, err := db.SelectOne[int64](firm.Client.Context(), query, args...)
	if err != nil {
		t.Fatal(err)
	}

	return n
}

func TestManualCaptureOpensALeadWithItsCardFollowUpsAndConsent(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	actor := firm.Admin().User.ID
	out, err := crmcapture.Capture(firm.Client.Context(), firm.Model.ID, crmcapture.Manual,
		crmcapture.Sender{Name: "Maria", Email: "Maria@Example.test", EmailVerified: true, Phone: "11999876543", PhoneVerified: true},
		crmcapture.Payload{
			EntryPoint: "staff_triage", Subject: "Assunto", ActorUserID: &actor, ConsentChannel: "telefone",
			Consents: crmcapture.Consents{SensitiveData: true, TextVersion: consent.Current().Version},
		})
	if err != nil {
		t.Fatal(err)
	}

	if !out.CreatedContact || !out.ConsentState.ServiceSensitiveData {
		t.Fatalf("outcome %+v", out)
	}

	id := out.ContactID
	if n := crmCount(t, firm, "select count(*) from follow_ups where contact_id = ?", id); n != 3 {
		t.Fatalf("follow-ups = %d", n)
	}

	if n := crmCount(t, firm, "select count(*) from opportunities where contact_id = ? and title = 'Atendimento inicial'", id); n != 1 {
		t.Fatalf("opportunities = %d", n)
	}

	if n := crmCount(t, firm, "select count(*) from contact_consents where contact_id = ? and channel = 'telefone'", id); n != 1 {
		t.Fatalf("consents = %d", n)
	}
}

func TestAnInboundMatchAttachesToTheOpenLeadAndRepliesCancelFollowUps(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	actor := firm.Admin().User.ID
	ctx := firm.Client.Context()
	sender := crmcapture.Sender{Name: "Ana", Email: "ana@example.test", EmailVerified: true}
	first, err := crmcapture.Capture(ctx, firm.Model.ID, crmcapture.Manual, sender, crmcapture.Payload{ActorUserID: &actor})
	if err != nil {
		t.Fatal(err)
	}

	again, err := crmcapture.Capture(ctx, firm.Model.ID, crmcapture.Manual, sender, crmcapture.Payload{ActorUserID: &actor, Subject: "Resposta"})
	if err != nil {
		t.Fatal(err)
	}

	if again.CreatedContact || again.ContactID != first.ContactID || again.InteractionID == nil {
		t.Fatalf("second capture %+v", again)
	}

	if n := crmCount(t, firm, "select count(*) from follow_ups where contact_id = ? and status = 'cancelled' and cancel_reason = 'replied'", first.ContactID); n != 3 {
		t.Fatalf("cancelled = %d", n)
	}
}
