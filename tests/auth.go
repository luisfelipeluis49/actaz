package tests

import (
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// ActingAs returns a client whose requests are the member's, in the member's
// firm. Derive every acting client from the firm's base client (as these
// helpers do), never from another acting client: they share one cookie jar.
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

// Visit makes a client send Inertia visits (X-Inertia): the shape the React
// pages receive. The asset version is read from a full page load.
func Visit(client *laraveltest.Client) *laraveltest.Client {
	match := pageVersion.FindStringSubmatch(client.Get("/").Body)
	version := ""

	if match != nil {
		version = match[1]
	}

	return client.WithHeader("X-Inertia", "true").WithHeader("X-Inertia-Version", version)
}
