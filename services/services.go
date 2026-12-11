// Package services wires the dependencies that handlers and jobs share.
package services

import (
	"context"

	laravel "go.laravel.com"
	"go.laravel.com/config"

	appconfig "github.com/luisfelipeluis49/actaz/config"
)

// Services holds the application's shared, goroutine-safe dependencies.
type Services struct {
	// Settings are the ActaZ settings read from the environment.
	Settings appconfig.Settings
}

// New builds Services once, while the application boots.
func New(env *config.Env, _ *laravel.App) Services {
	return Services{Settings: appconfig.Load(env)}
}

// From returns the Services of the application that serves ctx.
func From(ctx context.Context) *Services {
	return laravel.ServicesOf[*Services](ctx)
}
