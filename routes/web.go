// Package routes registers the application's route files.
package routes

import (
	"net/http"

	"go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/handlers/home"
)

// Web registers the browser routes. The health route (/up) is registered by
// the framework from bootstrap.Options.
func Web(route *routing.Router, _ *config.Config) {
	route.Get("/", home.Show).Name("home")

	route.Fallback(func(*web.Request) *web.Response {
		return web.Abort(http.StatusNotFound)
	})
}
