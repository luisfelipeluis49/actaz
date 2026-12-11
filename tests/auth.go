package tests

import (
	"sync"

	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ActingAs returns a client whose requests are the member's, in the member's
// firm. A test may alternate between members of different firms of one
// application (TestActingAsSwitchesBetweenFirmsOfOneApplication).
func (f *Firm) ActingAs(m *Member) *laraveltest.Client {
	f.T.Helper()

	return f.Client.ActingAs(&m.User).WithSession(map[string]any{tenancy.SessionFirmID: m.Membership.FirmID})
}

// WithPermissions returns a client acting as a new member of the firm whose
// profile holds exactly the given permission keys.
func (f *Firm) WithPermissions(keys ...string) *laraveltest.Client {
	f.T.Helper()

	return f.ActingAs(f.UserWith(keys...))
}

// Guest returns a client with no session, as a new browser.
func (f *Firm) Guest() *laraveltest.Client {
	return f.Client.NewBrowser()
}

// Client returns a client acting as the member.
func (m *Member) Client() *laraveltest.Client { return m.Firm.ActingAs(m) }

// JSON makes a client ask for JSON, as an API client does: errors become
// status codes (401, 403, 404, 422) instead of redirects.
func JSON(client *laraveltest.Client) *laraveltest.Client {
	return client.WithHeader("Accept", "application/json")
}

var assetVersions sync.Map // *laraveltest.Client -> string

// Visit makes a client send Inertia visits (X-Inertia): the shape the React
// pages receive. The asset version is read once per client from the page
// object of a full page load, not from any "version" text in the body.
func Visit(client *laraveltest.Client) *laraveltest.Client {
	version, ok := assetVersions.Load(client)
	if !ok {
		version, _ = assetVersions.LoadOrStore(client, pageVersion(client.Get("/")))
	}

	return client.WithHeader("X-Inertia", "true").WithHeader("X-Inertia-Version", version.(string))
}

// pageVersion is the version member of the page object of a response.
func pageVersion(res *webtest.Response) string {
	page, _ := decode(res)
	values, _ := page.(map[string]any)
	version, _ := values["version"].(string)

	return version
}
