package feature_test

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"

	"go.laravel.com/config"
	"go.laravel.com/laraveltest"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/tests"
)

type loginPage struct{}

func (loginPage) Component() string { return "Auth/Login" }

// ssrServer is a stand-in Inertia SSR server that records the components it renders.
type ssrServer struct {
	*httptest.Server
	mu         sync.Mutex
	components []string
}

func newSSRServer(t *testing.T) *ssrServer {
	t.Helper()

	server := &ssrServer{}
	server.Server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		body := make([]byte, 512)
		n, _ := r.Body.Read(body)
		server.mu.Lock()
		server.components = append(server.components, string(body[:n]))
		server.mu.Unlock()
		_, _ = w.Write([]byte(`{"head":[],"body":"<div id=\"ssr\"></div>"}`))
	}))
	t.Cleanup(server.Close)

	return server
}

func (s *ssrServer) rendered(component string) bool {
	s.mu.Lock()
	defer s.mu.Unlock()

	for _, body := range s.components {
		if strings.Contains(body, `"component":"`+component+`"`) {
			return true
		}
	}

	return false
}

func TestOnlyTheSitePagesAreServerRendered(t *testing.T) {
	server := newSSRServer(t)
	routes := func(route *routing.Router, _ *config.Config) {
		route.Get("/entrar", func(r *web.Request) *web.Response { return pages.Render(r, loginPage{}) })
	}
	client := tests.NewWithRoutes(t, routes, laraveltest.Env(map[string]string{
		"INERTIA_SSR":     "true",
		"INERTIA_SSR_URL": server.URL,
	}))

	client.Get("/").AssertOK().AssertSee(`id="ssr"`)
	client.Get("/entrar").AssertOK().AssertDontSee(`id="ssr"`)

	if !server.rendered("Site/Home") || server.rendered("Auth/Login") {
		t.Fatalf("SSR rendered %v, want only Site/Home", server.components)
	}
}
