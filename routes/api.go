package routes

import (
	laravel "go.laravel.com"
	fw "go.laravel.com/config"
	"go.laravel.com/routing"
	"go.laravel.com/web"
)

// API registers the stateless routes under /api (the Rust src/routes/api.rs).
func API(route *routing.Router, _ *fw.Config) {
	route.Get("/version", func(*web.Request) *web.Response {
		return web.JSON(map[string]string{"laravel": laravel.Version})
	})
}
