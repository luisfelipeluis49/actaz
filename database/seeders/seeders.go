// Package seeders lists the Go seeders. The Rust *.rs files in this directory
// are read-only until the cutover.
//
// Every seeder is additive: it looks up the natural key of each row and
// creates only what is missing, so a second run changes nothing and edited
// content survives (docs/migration/contract/seeds.md). The order matters: a
// seeder needs the rows of those before it.
package seeders

import (
	"context"

	laravel "go.laravel.com"
)

// quiet builds a seeder that fires no model events: seeding must not trigger
// the app's listeners (audit, notifications) for reference data.
func quiet(name string, run func(context.Context) error) laravel.Seeder {
	return laravel.Seeder{Name: name, Run: run, WithoutEvents: true}
}

// All lists the seeders in run order.
var All = []laravel.Seeder{
	quiet("firm", firm),
	quiet("finance-categories", financeCategories),
	quiet("access-control", accessControl),
	quiet("demo-users", demoUsers),
	quiet("demo-opportunity", demoOpportunity),
	quiet("court-calendar", courtCalendar),
	quiet("stagnation-rule", stagnationRule),
	quiet("intake-checklists", intakeChecklists),
}
