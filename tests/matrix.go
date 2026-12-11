package tests

import (
	"net/http"
	"strings"
	"testing"

	fw "go.laravel.com/config"
	"go.laravel.com/laraveltest"
	"go.laravel.com/routing"
	"go.laravel.com/webtest"
)

// missingID answers like a record that does not exist.
const missingID = 999_999_999

// Target is the record a request acts on.
type Target struct {
	ID   int64 // replaces {id} in the path
	Body any   // JSON body for POST, PUT, PATCH and DELETE
}

// Endpoint is one row of the security matrix.
type Endpoint struct {
	Name       string
	Method     string // GET, POST, PUT, PATCH or DELETE
	Path       string // may hold {id}
	Permission string // the key the route requires; "" for any signed-in member

	// Create makes the record the route acts on, in the given firm. Nil for
	// routes with no record (a list page): the wrong-firm case is skipped.
	Create func(t testing.TB, firm *Firm) Target

	// NoPermissionStatus is 403 (default) or 404 for routes that hide themselves.
	NoPermissionStatus int

	// Allowed checks the answer to a member who holds the permission. Default:
	// not a 401, 403 or 404 and not a server error
	// (judged on the route's own answer, before any redirect it sends).
	Allowed func(t testing.TB, res *webtest.Response)

	// Routes registers extra routes in the application of every case, for a
	// route the application does not ship. With adds options to it.
	Routes func(*routing.Router, *fw.Config)
	With   []laraveltest.Option
}

// RunSecurityMatrix runs the four cases of every row, each in its own
// subtest and application, in parallel:
//
//	guest             401
//	no permission     403 (or 404)
//	wrong firm        404, the same body as an ID that does not exist
//	permission        allowed
//
// Requests are JSON, so each refusal is a status code.
func RunSecurityMatrix(t *testing.T, rows []Endpoint) {
	t.Helper()

	for _, row := range rows {
		t.Run(row.Name, func(t *testing.T) {
			for _, c := range SecurityCases(row) {
				t.Run(c.Name, func(t *testing.T) {
					t.Parallel()
					c.Run(t, row)
				})
			}
		})
	}
}

// Case is one of the checks of a row.
type Case struct {
	Name string
	Run  func(t testing.TB, row Endpoint)
}

// SecurityCases lists the checks of a row; the harness tests run them under a
// recorder to prove that each one fails on a route that breaks its rule.
func SecurityCases(row Endpoint) []Case {
	cases := []Case{
		{"guest gets 401", caseGuest},
		{"no permission is refused", caseNoPermission},
		{"permission is allowed", casePermitted},
	}

	if row.Create != nil {
		cases = append(cases, Case{"wrong firm is a uniform 404", caseWrongFirm})
	}

	return cases
}

// firms builds the application of a case and its firm.
func firms(t testing.TB, row Endpoint) *Firm {
	t.Helper()

	return FirmIn(t, NewWithRoutes(t, row.Routes, row.With...))
}

// send issues the row's request as client, against the target.
func send(client *laraveltest.Client, row Endpoint, target Target) *webtest.Response {
	path := strings.ReplaceAll(row.Path, "{id}", itoa(target.ID))
	client = JSON(client)

	switch row.Method {
	case http.MethodGet:
		return client.GetJSON(path)
	case http.MethodPut:
		return client.PutJSON(path, target.Body)
	case http.MethodPatch:
		return client.PatchJSON(path, target.Body)
	case http.MethodDelete:
		return client.DeleteJSON(path, target.Body)
	}

	return client.PostJSON(path, target.Body)
}

func target(t testing.TB, row Endpoint, firm *Firm) Target {
	if row.Create == nil {
		return Target{}
	}

	return row.Create(t, firm)
}

func caseGuest(t testing.TB, row Endpoint) {
	firm := firms(t, row)

	send(firm.Guest(), row, target(t, row, firm)).AssertUnauthorized()
}

func caseNoPermission(t testing.TB, row Endpoint) {
	firm := firms(t, row)
	res := send(firm.WithPermissions(), row, target(t, row, firm))

	if row.NoPermissionStatus == http.StatusNotFound {
		res.AssertNotFound()
	} else {
		res.AssertForbidden()
	}
}

func caseWrongFirm(t testing.TB, row Endpoint) {
	mine := firms(t, row)
	theirs := mine.Another()
	client := mine.WithPermissions(permissions(row)...)

	foreign := send(client, row, row.Create(t, theirs))
	missing := send(client, row, Target{ID: missingID, Body: row.Create(t, mine).Body})
	AssertNotFound(t, foreign, missing)
}

func casePermitted(t testing.TB, row Endpoint) {
	firm := firms(t, row)
	res := send(firm.WithPermissions(permissions(row)...), row, target(t, row, firm))

	if row.Allowed != nil {
		row.Allowed(t, res)

		return
	}

	if status := firstStatus(res); denied(status) {
		t.Errorf("a member with %q was refused: status %d\n%s", row.Permission, status, excerpt(res.Body))
	}
}

// firstStatus is the status the route itself answered: the client follows
// redirects, and the page a redirect lands on may not exist yet.
func firstStatus(res *webtest.Response) int {
	if len(res.Redirects) > 0 {
		return res.Redirects[0].Status
	}

	return res.Status
}

func denied(status int) bool {
	return status == http.StatusUnauthorized || status == http.StatusForbidden ||
		status == http.StatusNotFound || status >= http.StatusInternalServerError
}

func permissions(row Endpoint) []string {
	if row.Permission == "" {
		return nil
	}

	return []string{row.Permission}
}
