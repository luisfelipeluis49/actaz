// Package commands holds the console commands of the application.
package commands

import (
	laravel "go.laravel.com"

	"github.com/luisfelipeluis49/actaz/services/domicilio"
)

// All lists the application's commands; bootstrap.Options registers them.
var All = []laravel.Command{
	NewSealedRotateKeys(domicilio.KeyRotators()),
	StagnationSweep{},
	VaultMigrateFilingProofs{},
	VaultSweepOrphans{},
	PublicationsImport{},
}
