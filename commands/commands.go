// Package commands holds the console commands of the application.
package commands

import (
	laravel "go.laravel.com"

	"github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/services/processmonitoring"
)

// All lists the application's commands; bootstrap.Options registers them.
var All = []laravel.Command{
	NewSealedRotateKeys(append(domicilio.KeyRotators(), processmonitoring.KeyRotators()...)),
	StagnationSweep{},
	VaultMigrateFilingProofs{},
	VaultSweepOrphans{},
	PublicationsImport{},
}
