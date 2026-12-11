package bootstrap

import (
	laravel "go.laravel.com"
	"go.laravel.com/config"
	"go.laravel.com/inertia"

	appconfig "github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/http/shared"
)

// middleware customizes the framework's defaults, which already provide the
// request id, trusted proxies and hosts, security headers, cookie encryption,
// the session and CSRF protection (docs/middleware.md).
func middleware(m *laravel.Middleware, _ *config.Config) {
	m.Replace(appconfig.Cors())
	m.Web.Append(inertiaMiddleware())
}

// inertiaMiddleware renders pages with the root view "app" (resources/go-views
// until CUTOVER), the shared props of the Rust app, and the Error page. The
// asset version is the hash of the Vite manifest, the framework default.
func inertiaMiddleware() inertia.Middleware {
	return inertia.Middleware{
		Share:     shared.Props,
		ErrorPage: "Error",
	}
}
