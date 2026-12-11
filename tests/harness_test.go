package tests_test

import (
	"fmt"
	"net/http"
	"slices"
	"strings"
	"testing"

	fw "go.laravel.com/config"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/routing"
	"go.laravel.com/web"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

// recorder stands in for *testing.T to prove an assertion fails.
type recorder struct {
	testing.TB
	failures []string
}

func (r *recorder) Helper() {}

func (r *recorder) Errorf(format string, args ...any) {
	r.failures = append(r.failures, fmt.Sprintf(format, args...))
}

func (r *recorder) Error(args ...any) { r.failures = append(r.failures, fmt.Sprint(args...)) }

func TestTheDemoProfilesCarryTheirSeededPermissions(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	want := map[string]int{
		tests.Administrator: 58, tests.AutonomousLawyer: 31, tests.SupervisedLawyer: 20, tests.Collaborator: 10,
	}

	for profile, count := range want {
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
	run(r)

	return r.failures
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
