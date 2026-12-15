package feature_test

import (
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/tests"
)

type contactCipherRow struct {
	Subject     *string `db:"subject"`
	Description *string `db:"description"`
}

type consentEvidenceRow struct {
	Purpose     string  `db:"purpose"`
	Status      string  `db:"status"`
	TextVersion string  `db:"text_version"`
	TextHash    string  `db:"text_hash"`
	Channel     string  `db:"channel"`
	IPAddress   *string `db:"ip_address"`
	UserAgent   *string `db:"user_agent"`
}

type interactionCipherRow struct {
	Summary      string `db:"summary"`
	AuthorUserID int64  `db:"author_user_id"`
	Kind         string `db:"kind"`
	Direction    string `db:"direction"`
}

func TestRotatesTriageAndConsentCiphertextWithoutChangingEvidence(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	firm := tests.FirmIn(t, client)
	contact := firm.Contact()
	grantID := seedOldTriageAndConsent(t, client, old, firm.Model.ID, contact.ID)
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	assertRotatedTriageAndConsent(t, client, current, firm.Model.ID, contact.ID, grantID)
}

func seedOldTriageAndConsent(t *testing.T, client *laraveltest.Client, old *crypt.Encrypter, firmID, contactID int64) int64 {
	t.Helper()
	_, _ = db.Exec(client.Context(), "UPDATE contacts SET subject = ?, description = ? WHERE firm_id = ? AND id = ?",
		old.EncryptString("Private subject"), old.EncryptString("Private description"), firmID, contactID)
	grantID, err := db.SelectOne[int64](client.Context(),
		`INSERT INTO contact_consents (firm_id, contact_id, purpose, status, text_version, text_hash, recorded_at, channel, ip_address, user_agent)
		 VALUES (?, ?, 'service_sensitive_data', 'active', 'test.v1', repeat('a', 64), '2026-12-03T10:00:00Z', 'website_form', ?, ?) RETURNING id`,
		firmID, contactID, old.EncryptString("192.0.2.10"), old.EncryptString("CRM rotation test"))
	if err != nil {
		t.Fatal(err)
	}
	return grantID
}

func assertRotatedTriageAndConsent(t *testing.T, client *laraveltest.Client, current *crypt.Encrypter, firmID, contactID, grantID int64) {
	t.Helper()
	c, err := db.SelectOne[contactCipherRow](client.Context(), "SELECT subject, description FROM contacts WHERE firm_id = ? AND id = ?", firmID, contactID)
	if err != nil {
		t.Fatal(err)
	}
	assertCurrentDecrypts(t, current, *c.Subject, "Private subject")
	assertCurrentDecrypts(t, current, *c.Description, "Private description")
	g, err := db.SelectOne[consentEvidenceRow](client.Context(),
		"SELECT purpose, status, text_version, text_hash, channel, ip_address, user_agent FROM contact_consents WHERE firm_id = ? AND id = ?", firmID, grantID)
	if err != nil {
		t.Fatal(err)
	}
	assertConsentEvidenceUnchanged(t, client, current, g, firmID, grantID)
}

func assertConsentEvidenceUnchanged(t *testing.T, client *laraveltest.Client, current *crypt.Encrypter, g consentEvidenceRow, firmID, grantID int64) {
	t.Helper()
	assertCurrentDecrypts(t, current, *g.IPAddress, "192.0.2.10")
	assertCurrentDecrypts(t, current, *g.UserAgent, "CRM rotation test")
	if g.Purpose != "service_sensitive_data" || g.Status != "active" || g.TextVersion != "test.v1" || g.Channel != "website_form" {
		t.Fatalf("consent evidence mutated: %+v", g)
	}
	assertAppendOnlyGuard(t, client, "UPDATE contact_consents SET text_version = 'edited' WHERE firm_id = ? AND id = ?", firmID, grantID)
}

func TestRotatesInteractionSummaryAndRestoresAppendOnlyGuard(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	firm := tests.FirmIn(t, client)
	admin := firm.Admin()
	contact := firm.Contact()
	oldSummary := old.EncryptString("Historic summary")
	id, err := db.SelectOne[int64](client.Context(),
		`INSERT INTO contact_interactions (firm_id, contact_id, author_user_id, kind, direction, occurred_at, summary)
		 VALUES (?, ?, ?, 'nota', 'interna', '2026-12-03T10:00:00Z', ?) RETURNING id`,
		firm.Model.ID, contact.ID, admin.User.ID, oldSummary)
	if err != nil {
		t.Fatal(err)
	}
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	assertRotatedInteraction(t, client, current, firm.Model.ID, id, admin.User.ID, oldSummary)
}

func assertRotatedInteraction(t *testing.T, client *laraveltest.Client, current *crypt.Encrypter, firmID, id, authorID int64, oldSummary string) {
	t.Helper()
	row, err := db.SelectOne[interactionCipherRow](client.Context(),
		"SELECT summary, author_user_id, kind, direction FROM contact_interactions WHERE firm_id = ? AND id = ?", firmID, id)
	if err != nil {
		t.Fatal(err)
	}
	assertCurrentDecrypts(t, current, row.Summary, "Historic summary")
	if row.AuthorUserID != authorID || row.Kind != "nota" || row.Direction != "interna" {
		t.Fatalf("interaction metadata mutated: %+v", row)
	}
	assertAppendOnlyGuard(t, client, "UPDATE contact_interactions SET summary = ? WHERE firm_id = ? AND id = ?", oldSummary, firmID, id)
}

func assertAppendOnlyGuard(t *testing.T, client *laraveltest.Client, query string, args ...any) {
	t.Helper()
	_, err := db.Exec(client.Context(), query, args...)
	if err == nil || !strings.Contains(err.Error(), "append-only") {
		t.Fatalf("expected append-only error, got %v", err)
	}
}

func assertCurrentDecrypts(t *testing.T, current *crypt.Encrypter, cipherText, want string) {
	t.Helper()
	got, err := current.DecryptString(cipherText)
	if err != nil || got != want {
		t.Fatalf("current decrypt = %q (err=%v), want %q", got, err, want)
	}
}
