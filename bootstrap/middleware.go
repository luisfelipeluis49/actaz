package bootstrap

import (
	laravel "go.laravel.com"
	"go.laravel.com/auth"
	fw "go.laravel.com/config"
	"go.laravel.com/inertia"

	appconfig "github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/http/shared"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// middleware customizes the framework's defaults, which already provide the
// request id, trusted proxies and hosts, security headers, cookie encryption,
// the session and CSRF protection (docs/middleware.md).
func middleware(m *laravel.Middleware, _ *fw.Config) {
	m.Replace(appconfig.Cors())
	// Order matters: the session finds the user, the membership check resolves
	// the firm, and Inertia reads both when it builds the shared props.
	m.Web.Append(auth.Session[models.User]{}, tenancy.ActiveMember{}, inertiaMiddleware())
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
