package tests

import (
	"context"
	"sync"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/siteassistant"
	"github.com/luisfelipeluis49/actaz/support/siteintake"
)

// Text returns a pointer to value, for the nullable identity fields.
func Text(value string) *string { return &value }

// PublishedIdentity is a site identity complete enough to open the intake.
func PublishedIdentity() models.PublicSiteIdentity {
	return models.PublicSiteIdentity{
		ResponsibleName: Text("Sociedade Teste"),
		Registrations:   []models.OabRegistration{{Number: "12345", State: "SP"}},
		RevocationEmail: Text("privacidade@example.test"),
	}
}

// SetIdentity stores identity as the firm's public site identity.
func (f *Firm) SetIdentity(identity models.PublicSiteIdentity) *Firm {
	f.T.Helper()

	if identity.Registrations == nil {
		identity.Registrations = []models.OabRegistration{}
	}

	f.Model.PublicSiteIdentity = &db.JSON[models.PublicSiteIdentity]{V: identity}
	f.update("public_site_identity", f.Model.PublicSiteIdentity)

	return f
}

// WithDomain gives the firm a custom domain, so requests with that Host
// resolve to it.
func (f *Firm) WithDomain(domain string) *Firm {
	f.T.Helper()

	f.Model.Domain = &domain
	f.update("domain", domain)

	return f
}

// Identity reads the firm's stored identity back.
func (f *Firm) Identity() models.PublicSiteIdentity {
	f.T.Helper()

	row, err := model.Query[models.Firm]().WhereEq("id", f.Model.ID).First(f.Client.Context())
	if err != nil {
		f.T.Fatal(err)
	}

	return row.SiteIdentity()
}

func (f *Firm) update(column string, value any) {
	f.T.Helper()

	_, err := db.Exec(f.Client.Context(), "UPDATE firms SET "+column+" = ? WHERE id = ?", value, f.Model.ID)
	if err != nil {
		f.T.Fatal(err)
	}
}

// PublishedSite gives the firm a unique domain and a complete identity, and
// returns the URL prefix ("http://domain") that routes a request to it.
func (f *Firm) PublishedSite() string {
	f.T.Helper()

	domain := Unique("site") + ".example.test"
	f.WithDomain(domain).SetIdentity(PublishedIdentity())

	return "http://" + domain
}

// Capture is one submission the intake handed to the CRM seam.
type Capture struct {
	FirmID  int64
	Channel string
	Sender  siteintake.Sender
	Payload siteintake.Payload
}

// Captures records what the intake sends to the registered capture pipeline.
type Captures struct {
	mutex sync.Mutex
	calls []Capture
}

// RecordCaptures puts a recording capturer on the services of client's
// application. Every test builds its own application, so tests that use it
// still run in parallel.
func RecordCaptures(t testing.TB, client *laraveltest.Client) *Captures {
	t.Helper()

	captures := &Captures{}
	services.From(client.Context()).SiteCapturer = captures

	return captures
}

// Capture implements siteintake.Capturer.
func (c *Captures) Capture(_ context.Context, firmID int64, channel string, sender siteintake.Sender, payload siteintake.Payload) error {
	c.mutex.Lock()
	defer c.mutex.Unlock()

	c.calls = append(c.calls, Capture{firmID, channel, sender, payload})

	return nil
}

// Calls returns the recorded submissions in order.
func (c *Captures) Calls() []Capture {
	c.mutex.Lock()
	defer c.mutex.Unlock()

	return append([]Capture(nil), c.calls...)
}

// FakeAssistant is a siteassistant.Provider that records what the site sends
// and answers with Reply (or fails with Err).
type FakeAssistant struct {
	Reply  siteassistant.Completion
	Err    error
	System string
	Turns  []siteassistant.Turn
	Asked  string
	Calls  int

	mutex sync.Mutex
}

// RegisterAssistant puts a fake provider on the services of client's application.
func RegisterAssistant(t testing.TB, client *laraveltest.Client, reply siteassistant.Completion) *FakeAssistant {
	t.Helper()

	fake := &FakeAssistant{Reply: reply}
	services.From(client.Context()).SiteAssistant = fake

	return fake
}

// Complete implements siteassistant.Provider.
func (a *FakeAssistant) Complete(_ context.Context, system string, history []siteassistant.Turn, question string) (siteassistant.Completion, error) {
	a.mutex.Lock()
	defer a.mutex.Unlock()

	a.Calls++
	a.System, a.Turns, a.Asked = system, history, question

	return a.Reply, a.Err
}

// WithFaq replaces the firm's public FAQ with one question.
func (f *Firm) WithFaq(question, answer string) *Firm {
	f.T.Helper()

	f.Model.FaqItems = db.JSON[[]models.FaqItem]{V: []models.FaqItem{{Question: question, Answer: answer}}}
	f.update("faq_items", f.Model.FaqItems)

	return f
}

// WithSlug renames the firm's slug, for tests that point the default-firm
// fallback (ACTAZ_DEFAULT_FIRM_SLUG) at a firm created after the application.
func (f *Firm) WithSlug(slug string) *Firm {
	f.T.Helper()

	f.Model.Slug = slug
	f.update("slug", slug)

	return f
}

// WithPhone sets the firm's institutional phone.
func (f *Firm) WithPhone(phone string) *Firm {
	f.T.Helper()

	f.Model.Phone = &phone
	f.update("phone", phone)

	return f
}

// WithConsent records one active newsletter consent of a website lead, the
// evidence that makes the firm's revocation channel mandatory. The CRM port
// owns the real capture pipeline; this writes only the rows SITE reads.
func (f *Firm) WithConsent() *Firm {
	f.T.Helper()

	_, err := db.Exec(f.Client.Context(),
		`INSERT INTO contact_consents (firm_id, contact_id, purpose, status, text_version, text_hash, recorded_at, channel)
		 VALUES (?, ?, 'newsletter', 'active', '2026-12-04.v1', repeat('a', 64), now(), 'website_form')`,
		f.Model.ID, f.insertLead())
	if err != nil {
		f.T.Fatalf("recording the consent: %v", err)
	}

	return f
}

func (f *Firm) insertLead() int64 {
	f.T.Helper()

	ids, err := db.Select[int64](f.Client.Context(),
		`INSERT INTO contacts (firm_id, contact_type, status, source, name)
		 VALUES (?, 'lead', 'active', 'website_form', 'Joana Silva') RETURNING id`, f.Model.ID)
	if err != nil || len(ids) != 1 {
		f.T.Fatalf("creating the lead: %v", err)
	}

	return ids[0]
}

// One returns the only recorded submission and fails the test when there is
// none or more than one.
func (c *Captures) One(t testing.TB) Capture {
	t.Helper()

	calls := c.Calls()
	if len(calls) != 1 {
		t.Fatalf("want exactly one capture, got %d: %+v", len(calls), calls)
	}

	return calls[0]
}

// AssertCount fails the test unless exactly n submissions were captured.
func (c *Captures) AssertCount(t testing.TB, n int) {
	t.Helper()

	if calls := c.Calls(); len(calls) != n {
		t.Fatalf("want %d captures, got %d: %+v", n, len(calls), calls)
	}
}

// AssertNone fails the test when anything reached the capture pipeline.
func (c *Captures) AssertNone(t testing.TB) {
	t.Helper()

	if calls := c.Calls(); len(calls) != 0 {
		t.Fatalf("nothing may be captured, got %d: %+v", len(calls), calls)
	}
}

// AssertCalls fails the test unless the provider was asked exactly n times.
func (a *FakeAssistant) AssertCalls(t testing.TB, n int) {
	t.Helper()

	a.mutex.Lock()
	defer a.mutex.Unlock()

	if a.Calls != n {
		t.Fatalf("the provider was asked %d times, want %d", a.Calls, n)
	}
}
