// Package migrations lists the Go migrations. The first wave adds the baseline
// schema (see docs/migration/contract/schema.md); the Rust *.rs files in this
// directory are read-only until the cutover.
package migrations

import "go.laravel.com/db"

// All lists the migrations in order.
var All = []db.Migration{}
