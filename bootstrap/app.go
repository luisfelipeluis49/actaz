// Package bootstrap configures the ActaZ application.
package bootstrap

import (
	laravel "go.laravel.com"
	"go.laravel.com/db"
	"go.laravel.com/db/postgres"

	"github.com/luisfelipeluis49/actaz/commands"
	"github.com/luisfelipeluis49/actaz/database/migrations"
	"github.com/luisfelipeluis49/actaz/database/seeders"
	"github.com/luisfelipeluis49/actaz/listeners/activitylog"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/resources"
	"github.com/luisfelipeluis49/actaz/routes"
	"github.com/luisfelipeluis49/actaz/services"
)

// Options returns the application's configuration. Production and tests both
// start from it, so tests run the application that ships.
func Options() laravel.Options {
	return laravel.Options{
		Routes: laravel.Routes{
			Web:    routes.Web,
			Health: "/up",
		},
		Views:      resources.Views,
		Middleware: middleware,
		Configure:  configureDisks,
		Drivers:    []db.Driver{postgres.Driver},
		Migrations: migrations.All,
		Seeders:    seeders.All,
		Commands:   commands.All,
		Listeners:  activitylog.All,
		Services:   laravel.BuildServices(services.New),
		Users:      []laravel.UserProvider{laravel.Users[models.User](models.Users{})},
	}
}
