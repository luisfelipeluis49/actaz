package routes

import (
	"go.laravel.com/config"
	"go.laravel.com/routing"

	"github.com/luisfelipeluis49/actaz/handlers/system"
)

// API registers the stateless routes, served under /api.
func API(route *routing.Router, _ *config.Config) {
	route.Get("/health", system.Health)
}
