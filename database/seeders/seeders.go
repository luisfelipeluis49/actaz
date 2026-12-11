// Package seeders lists the Go seeders. The Rust *.rs files in this directory
// are read-only until the cutover.
//
// Every seeder is additive: it looks up the natural key of each row and
// creates only what is missing, so a second run changes nothing and edited
// content survives (docs/migration/contract/seeds.md). The order matters: a
// seeder needs the rows of those before it.
package seeders

import laravel "go.laravel.com"

// All lists the seeders in run order.
var All = []laravel.Seeder{
	{Name: "firm", Run: firm, WithoutEvents: true},
	{Name: "finance-categories", Run: financeCategories, WithoutEvents: true},
	{Name: "profiles", Run: profiles, WithoutEvents: true},
	{Name: "permissions", Run: permissions, WithoutEvents: true},
	{Name: "grants", Run: grants, WithoutEvents: true},
	{Name: "demo-users", Run: demoUsers, WithoutEvents: true},
	{Name: "demo-opportunity", Run: demoOpportunity, WithoutEvents: true},
	{Name: "court-calendar", Run: courtCalendar, WithoutEvents: true},
	{Name: "stagnation-rule", Run: stagnationRule, WithoutEvents: true},
	{Name: "intake-checklists", Run: intakeChecklists, WithoutEvents: true},
}
