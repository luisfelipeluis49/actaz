// Package commands holds the console commands of the application.
package commands

import laravel "go.laravel.com"

// All lists the application's commands; bootstrap.Options registers them.
var All = []laravel.Command{
	NewSealedRotateKeys(nil),
	StagnationSweep{},
	VaultMigrateFilingProofs{},
	VaultSweepOrphans{},
	PublicationsImport{},
}
