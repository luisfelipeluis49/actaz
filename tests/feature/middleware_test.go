package feature_test

import (
	"net/url"
	"strings"
	"testing"
	"time"

	fw "go.laravel.com/config"
	"go.laravel.com/laraveltest"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestACrossSiteFormWithoutATokenIsRefusedWithTheCSRFAnswer(t *testing.T) {
	client := tests.JSON(seeded(t)).WithHeader("Sec-Fetch-Site", "cross-site")

	client.Post("/login", login(demoAdmin, demoPassword)).
		AssertForbidden().
		AssertHeader("X-CSRF-Error", "token-mismatch").
		AssertJSONPath("message", "CSRF token mismatch.")
}

func TestEveryResponseCarriesTheSecurityHeaders(t *testing.T) {
	client := tests.New(t)

	for _, path := range []string{"/", "/login", "/nao-existe"} {
		client.Get(path).
			AssertHeader("X-Frame-Options", "SAMEORIGIN").
			AssertHeader("X-Content-Type-Options", "nosniff")
	}
}

func TestTheSessionCookieIsHttpOnlyAndSameSiteLax(t *testing.T) {
	line := sessionCookie(t, tests.New(t).Get("/login").AssertOK().Header.Values("Set-Cookie"))

	for _, flag := range []string{"HttpOnly", "SameSite=Lax", "Path=/"} {
		if !strings.Contains(line, flag) {
			t.Errorf("session cookie %q lacks %s", line, flag)
		}
	}
}

func TestTheSessionCookieIsSecureOverHTTPSInProduction(t *testing.T) {
	client := tests.New(t, laraveltest.Env(map[string]string{"APP_ENV": "production"}))
	line := sessionCookie(t, client.Get("https://localhost/login").AssertOK().Header.Values("Set-Cookie"))

	if !strings.Contains(line, "Secure") {
		t.Errorf("production session cookie %q lacks Secure over https", line)
	}
}

// sessionCookie returns the Set-Cookie line of the session cookie.
func sessionCookie(t *testing.T, lines []string) string {
	t.Helper()

	for _, line := range lines {
		if strings.Contains(line, "_session=") {
			return line
		}
	}

	t.Fatal("the response sets no session cookie")

	return ""
}

func flashRoutes(route *routing.Router, _ *fw.Config) {
	route.Post("/_test/flash", func(*web.Request) *web.Response {
		return web.Redirect("/login").With("status", "Salvo.")
	})
}

func TestTheFlashMessageIsShownOnceThenGone(t *testing.T) {
	client := tests.Visit(tests.NewWithRoutes(t, flashRoutes))

	client.Post("/_test/flash", url.Values{}).AssertInertia("Auth/Login").AssertProp("status", "Salvo.")
	client.Get("/login").AssertInertia("Auth/Login").AssertProp("status", nil)
}

func TestTheCopyrightYearFollowsSaoPauloAtNewYear(t *testing.T) {
	client := tests.New(t)

	// 02:00 UTC on 1 January is still 23:00 on 31 December in São Paulo (UTC-3).
	client.TravelTo(time.Date(2027, 1, 1, 2, 0, 0, 0, time.UTC)).Get("/").AssertProp("copyrightYear", 2026)
	client.TravelTo(time.Date(2027, 1, 1, 3, 30, 0, 0, time.UTC)).Get("/").AssertProp("copyrightYear", 2027)
}
