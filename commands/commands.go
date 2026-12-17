// Package commands holds the console commands of the application.
package commands

import (
	laravel "go.laravel.com"

	"github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/services/processmonitoring"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// All lists the application's commands; bootstrap.Options registers them.
var All = []laravel.Command{
	NewSealedRotateKeys(rotators()),
	StagnationSweep{},
	VaultMigrateFilingProofs{},
	VaultSweepOrphans{},
	PublicationsImport{},
}

func rotators() []sealed.ServiceRotator {
	out := append([]sealed.ServiceRotator{}, legalcase.KeyRotators()...)
	out = append(out, domicilio.KeyRotators()...)

	return append(out, processmonitoring.KeyRotators()...)
}
