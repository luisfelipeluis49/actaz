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
	out := manualTriage(t, firm)

	if !out.CreatedContact || !out.ConsentState.ServiceSensitiveData {
		t.Fatalf("outcome %+v", out)
	}

	for query, want := range map[string]int64{
		"select count(*) from follow_ups where contact_id = ?":                                      3,
		"select count(*) from opportunities where contact_id = ? and title = 'Atendimento inicial'": 1,
		"select count(*) from contact_consents where contact_id = ? and channel = 'telefone'":       1,
	} {
		if n := crmCount(t, firm, query, out.ContactID); n != want {
			t.Fatalf("%s = %d, want %d", query, n, want)
		}
	}
}

func manualTriage(t *testing.T, firm *tests.Firm) crmcapture.Outcome {
	t.Helper()

	actor := firm.Admin().User.ID
	sender := crmcapture.Sender{Name: "Maria", Email: "Maria@Example.test", EmailVerified: true, Phone: "11999876543", PhoneVerified: true}
	out, err := crmcapture.Capture(firm.Client.Context(), firm.Model.ID, crmcapture.Manual, sender, crmcapture.Payload{
		EntryPoint: "staff_triage", Subject: "Assunto", ActorUserID: &actor, ConsentChannel: "telefone",
		Consents: crmcapture.Consents{SensitiveData: true, TextVersion: consent.Current().Version},
	})
	if err != nil {
		t.Fatal(err)
	}

	return out
}

func TestAnInboundMatchAttachesToTheOpenLeadAndRepliesCancelFollowUps(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	first := capturePing(t, firm, "")
	again := capturePing(t, firm, "Resposta")

	if again.CreatedContact || again.ContactID != first.ContactID || again.InteractionID == nil {
		t.Fatalf("second capture %+v", again)
	}

	query := "select count(*) from follow_ups where contact_id = ? and status = 'cancelled' and cancel_reason = 'replied'"
	if n := crmCount(t, firm, query, first.ContactID); n != 3 {
		t.Fatalf("cancelled = %d", n)
	}
}

// capturePing captures the same verified sender again, as the staff would.
func capturePing(t *testing.T, firm *tests.Firm, subject string) crmcapture.Outcome {
	t.Helper()

	actor := firm.Admin().User.ID
	sender := crmcapture.Sender{Name: "Ana", Email: "ana@example.test", EmailVerified: true}
	out, err := crmcapture.Capture(firm.Client.Context(), firm.Model.ID, crmcapture.Manual, sender,
		crmcapture.Payload{ActorUserID: &actor, Subject: subject})
	if err != nil {
		t.Fatal(err)
	}

	return out
}
