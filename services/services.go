// Package services wires the dependencies that handlers and jobs share.
package services

import (
	"context"

	laravel "go.laravel.com"
	"go.laravel.com/config"
)

// Services holds the application's shared, goroutine-safe dependencies.
type Services struct{}

// New builds Services once, while the application boots.
func New(*config.Env, *laravel.App) Services {
	return Services{}
}

// From returns the Services of the application that serves ctx.
func From(ctx context.Context) *Services {
	return laravel.ServicesOf[*Services](ctx)
}
