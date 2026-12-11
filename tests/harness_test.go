package tests_test

import (
	"fmt"
	"net/http"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/auth"
	fw "go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/routing"
	"go.laravel.com/web"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/tests"
)

// recorder stands in for *testing.T to prove an assertion fails. With a real
// T inside (TB set) it records Errorf and Error and hands everything else to
// that T, so laraveltest.New(recorder) still cleans up and a framework Fatal
// still stops the test. Without one (the zero recorder) nothing may reach a
// nil TB: Fatalf and FailNow record and stop the run with stopped, Cleanup
// keeps the function for finish, and Name answers.
type recorder struct {
	testing.TB
	failures []string
	cleanups []func()
}

type stopped struct{}

func (r *recorder) Helper() {}

func (r *recorder) Errorf(format string, args ...any) {
	r.failures = append(r.failures, fmt.Sprintf(format, args...))
}

func (r *recorder) Error(args ...any) { r.failures = append(r.failures, fmt.Sprint(args...)) }

func (r *recorder) Fatalf(format string, args ...any) {
	if r.TB != nil {
		r.TB.Fatalf(format, args...)
	}

	r.Errorf(format, args...)
	panic(stopped{})
}

func (r *recorder) FailNow() {
	if r.TB != nil {
		r.TB.FailNow()
	}

	panic(stopped{})
}

func (r *recorder) Cleanup(run func()) {
	if r.TB != nil {
		r.TB.Cleanup(run)

		return
	}

	r.cleanups = append(r.cleanups, run)
}

func (r *recorder) Name() string {
	if r.TB != nil {
		return r.TB.Name()
	}

	return "recorder"
}

// finish runs the cleanups of a zero recorder, newest first.
func (r *recorder) finish() {
	for i := len(r.cleanups) - 1; i >= 0; i-- {
		r.cleanups[i]()
	}
}

// pinnedGrants are the grants of docs/migration/contract/seeds.md (119 in
// total). WHY pinned: a change to a profile's permissions is a contract
// change and must fail here, so the module tests that rely on a profile's
// reach are reviewed with it.
var pinnedGrants = map[string]int{
	tests.Administrator: 58, tests.AutonomousLawyer: 31, tests.SupervisedLawyer: 20, tests.Collaborator: 10,
}

func TestTheDemoProfilesCarryTheirSeededPermissions(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	for profile, count := range pinnedGrants {
		if got := len(firm.User(profile).Permissions); got != count {
			t.Errorf("%s holds %d permissions, want %d (seeds.md)", profile, got, count)
		}
	}

	if firm.Supervised().Membership.SupervisionKind == nil {
		t.Error("a supervised lawyer needs a supervision kind")
	}
}

func TestUserWithGrantsExactlyTheKeysAndTheRealResolutionSeesThem(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	member := firm.UserWith("agenda.view", "adm.users.manage")

	want := []string{"adm.users.manage", "agenda.view"}
	if !slices.Equal(member.Permissions, want) {
		t.Errorf("permissions %v, want %v", member.Permissions, want)
	}

	tests.AssertInertia(t, member.Client().Get("/erp"), "Erp/Dashboard", map[string]any{
		"auth.permissions": want, "auth.is_administrator": false,
	})
}

func TestTwoFirmsShareOneApplicationButNotTheirRows(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)

	if mine.Model.ID == theirs.Model.ID || mine.Client != theirs.Client {
		t.Fatal("two firms must be distinct rows of one application")
	}

	mine.Admin()
	n, err := model.Query[models.FirmUser]().WhereEq("firm_id", theirs.Model.ID).Count(theirs.Client.Context())
	if err != nil || n != 0 {
		t.Errorf("the other firm has %d members (%v), want 0", n, err)
	}
}

func TestAGuestClientHasNoSession(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	firm.Admin().Client().Get("/erp").AssertOK()

	tests.AssertUnauthenticated(t, firm.Guest().Get("/erp"))
	tests.AssertUnauthenticated(t, tests.JSON(firm.Guest()).GetJSON("/erp"))
}

func TestTheFrozenClockSpeaksSaoPaulo(t *testing.T) {
	t.Parallel()

	client := tests.FreezeAt(t, tests.New(t), "2026-03-10 23:30")

	if got := tests.InSaoPaulo(client.Now()).Format("2006-01-02 15:04 -0700"); got != "2026-03-10 23:30 -0300" {
		t.Errorf("the frozen clock reads %s", got)
	}

	if got := tests.Today(client).Format("2006-01-02"); got != "2026-03-10" {
		t.Errorf("today in São Paulo is %s, want 2026-03-10 (it is already the 11th in UTC)", got)
	}
}

func failures(run func(t testing.TB)) []string {
	r := &recorder{}

	func() {
		defer func() {
			if p := recover(); p != nil && p != (stopped{}) {
				panic(p)
			}
		}()
		defer r.finish()
		run(r)
	}()

	return r.failures
}

func TestTheRecorderSurvivesCleanupNameAndFatal(t *testing.T) {
	t.Parallel()

	cleaned := false
	got := failures(func(r testing.TB) {
		r.Cleanup(func() { cleaned = true })
		_ = r.Name()
		r.Fatalf("stop %d", 1)
		r.Errorf("never reached")
	})

	if !cleaned || len(got) != 1 || got[0] != "stop 1" {
		t.Errorf("cleaned %v, failures %v", cleaned, got)
	}
}

// jsonResponse serves body as JSON and returns the response to GET /_test/json.
func jsonResponse(t *testing.T, body string) *webtest.Response {
	t.Helper()

	client := tests.NewWithRoutes(t, func(route *routing.Router, _ *fw.Config) {
		route.Get("/_test/json", func(*web.Request) *web.Response {
			res := web.Text(body)
			res.Header.Set("Content-Type", "application/json")

			return res
		})
	})

	return client.GetJSON("/_test/json")
}

// notFound serves two 404 pages that differ when kind differs.
func notFound(t *testing.T) *laraveltest.Client {
	t.Helper()

	return tests.NewWithRoutes(t, func(route *routing.Router, _ *fw.Config) {
		route.Get("/_test/gone/{kind}", func(r *web.Request) *web.Response {
			return web.Text("gone " + r.PathValue("kind")).WithStatus(http.StatusNotFound)
		})
	})
}

func TestAssertNoLeakFindsKeysAndValuesAnywhere(t *testing.T) {
	t.Parallel()

	res := jsonResponse(t, `{"user":{"name":"A","Password":"x"},"items":[{"note":"hash $2y$12$abc"}]}`)

	for _, token := range []string{"password", "$2y$12$abc"} {
		if len(failures(func(r testing.TB) { tests.AssertNoLeak(r, res, token) })) != 1 {
			t.Errorf("a leak of %q was not reported", token)
		}
	}

	if got := failures(func(r testing.TB) { tests.AssertNoLeak(r, res, "remember_token") }); len(got) != 0 {
		t.Errorf("no leak, yet: %v", got)
	}
}

func TestAssertEmptyArrayNotNullRejectsNullAndMissing(t *testing.T) {
	t.Parallel()

	res := jsonResponse(t, `{"data":{"rows":[],"broken":null}}`)

	if got := failures(func(r testing.TB) { tests.AssertEmptyArrayNotNull(r, res, "data.rows") }); len(got) != 0 {
		t.Errorf("an empty array passes: %v", got)
	}

	got := failures(func(r testing.TB) { tests.AssertEmptyArrayNotNull(r, res, "data.broken", "data.gone") })
	if len(got) != 2 || !strings.Contains(got[0], "not an array") {
		t.Errorf("null and missing must fail: %v", got)
	}
}

func TestAssertNotFoundDemandsTheSameBody(t *testing.T) {
	t.Parallel()

	client := notFound(t)
	foreign, missing := client.Get("/_test/gone/a"), client.Get("/_test/gone/a")

	if got := failures(func(r testing.TB) { tests.AssertNotFound(r, foreign, missing) }); len(got) != 0 {
		t.Errorf("identical 404s pass: %v", got)
	}

	other := client.Get("/_test/gone/b")
	if got := failures(func(r testing.TB) { tests.AssertNotFound(r, other, missing) }); len(got) != 1 {
		t.Errorf("a 404 that differs must fail: %v", got)
	}
}

func TestActingAsSwitchesBetweenFirmsOfOneApplication(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	first, second := mine.Admin(), theirs.Admin()

	for _, member := range []*tests.Member{first, second, first, second} {
		member.Client().Get("/erp").AssertOK().AssertProp("firm.slug", member.Firm.Model.Slug)
	}
}

// brokenRoutes serves two routes that break one rule each:
// /_test/open/{id} never checks a permission or a firm; /_test/unscoped/{id}
// checks the permission but loads the member by ID in any firm.
func brokenRoutes(route *routing.Router, _ *fw.Config) {
	mutateFirst(route)
	signedIn := route.Middleware(auth.Authenticate{})

	signedIn.Get("/_test/open/{id}", func(*web.Request) *web.Response { return web.Text("ok") })
	signedIn.Get("/_test/unscoped/{id}", func(r *web.Request) *web.Response {
		if !tenancy.Can(r, "agenda.view") {
			return web.Abort(http.StatusForbidden)
		}

		member, err := model.FromRoute[models.FirmUser](r, "id")
		if err != nil {
			return web.Fail(err)
		}

		return web.JSON(member)
	})
}

// mutateFirst bumps the revision and only then checks permission and firm.
func mutateFirst(route *routing.Router) {
	route.Middleware(auth.Authenticate{}).Get("/_test/mutates/{id}", func(r *web.Request) *web.Response {
		member, err := model.FromRoute[models.FirmUser](r, "id")
		if err != nil {
			return web.Fail(err)
		}

		if _, err = db.Exec(r, "UPDATE firm_user SET revision = revision + 1 WHERE id = ?", member.ID); err != nil {
			return web.Fail(err)
		}

		return refuseAfterWriting(r, member)
	})
}

func refuseAfterWriting(r *web.Request, member models.FirmUser) *web.Response {
	switch {
	case !tenancy.Can(r, "agenda.view"):
		return web.Abort(http.StatusForbidden)
	case member.FirmID != tenancy.FirmID(r):
		return web.Abort(http.StatusNotFound)
	}

	return web.Text("ok")
}

func revisionOf(t testing.TB, firm *tests.Firm, id int64) any {
	member, err := model.Find[models.FirmUser](firm.Client.Context(), id)
	if err != nil {
		t.Fatal(err)
	}

	return member.Revision
}

func membership(_ testing.TB, firm *tests.Firm) tests.Target {
	return tests.Target{ID: firm.Staff().Membership.ID}
}

// failedCases runs the cases of a row under a recorder and returns the names
// of those that reported a failure.
func failedCases(t *testing.T, row tests.Endpoint) []string {
	t.Helper()

	var failed []string

	for _, c := range tests.SecurityCases(row) {
		r := &recorder{TB: t}
		c.Run(r, row)

		if len(r.failures) > 0 {
			failed = append(failed, c.Name)
		}
	}

	slices.Sort(failed)

	return failed
}

func TestTheMatrixCatchesARouteWithNoPermissionCheckAndNoFirmScope(t *testing.T) {
	t.Parallel()

	got := failedCases(t, tests.Endpoint{
		Name: "open", Method: tests.MethodGet, Path: "/_test/open/{id}",
		Permission: "agenda.view", Create: membership, Routes: brokenRoutes,
	})

	want := []string{"no permission is refused", "wrong firm is a uniform 404"}
	if !slices.Equal(got, want) {
		t.Errorf("an open route failed %v, want %v", got, want)
	}
}

func TestTheMatrixCatchesARouteThatLoadsRecordsOfAnotherFirm(t *testing.T) {
	t.Parallel()

	got := failedCases(t, tests.Endpoint{
		Name: "unscoped", Method: tests.MethodGet, Path: "/_test/unscoped/{id}",
		Permission: "agenda.view", Create: membership, Routes: brokenRoutes,
	})

	if want := []string{"wrong firm is a uniform 404"}; !slices.Equal(got, want) {
		t.Errorf("an unscoped route failed %v, want %v", got, want)
	}
}

func wrongShapes(route *routing.Router, _ *fw.Config) {
	route.Get("/_test/redirects", func(*web.Request) *web.Response { return web.Redirect("/login") })
	route.Get("/_test/denies", func(*web.Request) *web.Response { return web.Abort(http.StatusUnauthorized) })
}

// shapeFailures returns how many failures AssertUnauthenticated reports.
func shapeFailures(r *recorder, res *webtest.Response) int {
	before := len(r.failures)
	tests.AssertUnauthenticated(r, res)

	return len(r.failures) - before
}

type shapeCase struct {
	name   string
	res    *webtest.Response
	failed bool
}

func shapeCases(client *laraveltest.Client) []shapeCase {
	api := tests.JSON(client)

	return []shapeCase{
		{"a JSON guest gets 401", api.GetJSON("/_test/denies"), false},
		{"a browser guest is redirected to the login", client.Get("/_test/redirects"), false},
		{"a JSON guest sent to the login page", api.GetJSON("/_test/redirects"), true},
		{"a browser guest that gets a bare 401", client.Get("/_test/denies"), true},
	}
}

func TestAssertUnauthenticatedDemandsTheShapeOfTheRequest(t *testing.T) {
	t.Parallel()

	r := &recorder{TB: t} // the client reports the framework's failures here

	for _, c := range shapeCases(tests.NewWithRoutes(r, wrongShapes)) {
		if got := shapeFailures(r, c.res) > 0; got != c.failed {
			t.Errorf("%s: failed=%v, want %v", c.name, got, c.failed)
		}
	}
}

func TestTheMatrixCatchesARouteThatWritesBeforeItRefuses(t *testing.T) {
	t.Parallel()

	row := tests.Endpoint{
		Name: "mutates", Method: tests.MethodGet, Path: "/_test/mutates/{id}",
		Permission: "agenda.view", Create: membership, Routes: brokenRoutes,
	}

	if got := failedCases(t, row); len(got) != 0 {
		t.Fatalf("without State the refusals look right, got %v", got)
	}

	row.State = revisionOf
	want := []string{"no permission is refused", "wrong firm is a uniform 404"}

	if got := failedCases(t, row); !slices.Equal(got, want) {
		t.Errorf("with State failed %v, want %v", got, want)
	}
}
