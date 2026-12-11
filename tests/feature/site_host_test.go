package feature_test

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/tests"
)

// onHost sends GET path with the given Host header, kept exactly as written
// (case, port, trailing dot) the way a browser or proxy would send it.
func onHost(client *laraveltest.Client, host, path string) *webtest.Response {
	return client.Do(httptest.NewRequest(http.MethodGet, "http://"+host+path, nil))
}

// SITE reads APP_ENV for the default-firm fallback apart from the framework's
// App.Env, which laraveltest forces to testing (the Rust test pinned the
// config environment for the same reason), so Env alone selects the rule.
func inEnvironment(name string) laraveltest.Option {
	return laraveltest.Env(map[string]string{"APP_ENV": name})
}

func TestProductionPublicRoutesRequireAMatchingDomainButErpUsesMembership(t *testing.T) {
	t.Parallel()

	client := tests.New(t, inEnvironment("production"))
	firm, second := tests.FirmIn(t, client), tests.FirmIn(t, client)
	domain := tests.Unique("second") + ".example.test"
	second.WithDomain(domain)

	assertUnmatchedHostIsNotFound(t, client, "unmatched.example.test")
	assertHostFormsResolveTo(t, client, domain, second)
	onHost(client, "unmatched.example.test", "/up").AssertOK()

	firm.Admin().Client().Get("http://unmatched.example.test"+identitySettings).
		AssertOK().AssertProp("firm_id", firm.Model.ID)
}

func assertUnmatchedHostIsNotFound(t *testing.T, client *laraveltest.Client, host string) {
	t.Helper()

	for _, path := range []string{
		"/", "/escritorio", "/atuacao", "/atuacao/direito-tributario", "/clientes", "/contato", "/agendamento",
		"/privacidade", "/sitemap.xml", "/robots.txt",
	} {
		onHost(client, host, path).AssertStatus(http.StatusNotFound)
	}

	for _, path := range []string{"/contato", "/agendamento", "/chatbot/leads", "/chatbot/messages"} {
		request := httptest.NewRequest(http.MethodPost, "http://"+host+path, strings.NewReader("{}"))
		request.Header.Set("Content-Type", "application/json")

		client.Do(request).AssertStatus(http.StatusNotFound)
	}
}

// assertHostFormsResolveTo sends the host the way proxies and browsers write
// it (upper case, with a port, with a trailing dot) and expects the one firm.
func assertHostFormsResolveTo(t *testing.T, client *laraveltest.Client, domain string, firm *tests.Firm) {
	t.Helper()

	for _, host := range []string{strings.ToUpper(domain), domain + ":8443", strings.ToUpper(domain) + ".:8443"} {
		onHost(client, host, "/privacidade").AssertOK().AssertInertia("Site/Privacy").
			AssertProp("controller.name", firm.Model.Name)
	}
}

func TestLocalSiteNormalizesHostsAndFallsBackToTheDefaultFirm(t *testing.T) {
	t.Parallel()

	slug := tests.Unique("padrao")
	client := tests.New(t, inEnvironment("local"), laraveltest.Env(map[string]string{"ACTAZ_DEFAULT_FIRM_SLUG": slug, "APP_ENV": "local"}))
	fallback := tests.FirmIn(t, client).WithSlug(slug)
	second := tests.FirmIn(t, client)
	domain := tests.Unique("second") + ".example.test"
	second.WithDomain(domain)

	for _, host := range []string{strings.ToUpper(domain) + ".", domain + ".:8443"} {
		onHost(client, host, "/privacidade").AssertOK().AssertProp("controller.name", second.Model.Name)
	}

	onHost(client, "unmatched.example.test", "/privacidade").AssertOK().AssertProp("controller.name", fallback.Model.Name)
}
