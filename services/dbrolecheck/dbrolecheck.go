// Package dbrolecheck is the least-privilege check of the runtime database
// role (#223, ADR 0076).
//
// ADR 0003 isolates tenants by firm_id in application code, not by Postgres
// row-level security. The boot check therefore only guards against an
// over-privileged role. A role that owns its tables is expected (it is also
// the migration role) and is never flagged.
package dbrolecheck

import (
	"context"
	"log/slog"
	"strings"

	"go.laravel.com/db"
)

// RoleAttributes are the attributes of the runtime role, read from pg_roles.
type RoleAttributes struct {
	Superuser  bool `db:"rolsuper"`
	BypassRLS  bool `db:"rolbypassrls"`
	CreateRole bool `db:"rolcreaterole"`
	CreateDB   bool `db:"rolcreatedb"`
}

// Verdict is what the boot check does with a role.
type Verdict int

// The verdicts.
const (
	Ok Verdict = iota
	Warn
	Refuse
)

// Outcome says what happened when the check ran.
type Outcome struct {
	// Skipped is true outside production or when the process does not serve HTTP.
	Skipped bool
	// Unverified is true when the query failed or returned no row.
	Unverified bool
	Verdict    Verdict
}

// Assess refuses a superuser; BYPASSRLS or CREATEROLE only warns. CREATEDB alone is tolerated.
func Assess(role RoleAttributes) Verdict {
	switch {
	case role.Superuser:
		return Refuse
	case role.BypassRLS || role.CreateRole:
		return Warn
	default:
		return Ok
	}
}

// ServesHTTP is true when the process serves HTTP: no command, "serve", or
// only options (--port 80), never migrate, db:seed or another command. An
// unrecognized shape counts as a console command.
func ServesHTTP(args []string) bool {
	previous := ""
	for _, arg := range args {
		valueOfOption := previous == "--port" || previous == "--host"
		previous = arg
		if !strings.HasPrefix(arg, "-") && !valueOfOption {
			return arg == "serve"
		}
	}

	return true
}

// Enforced is true only in production while serving HTTP.
func Enforced(production bool, args []string) bool {
	return production && ServesHTTP(args)
}

// Run runs the check for the environment and process arguments against the
// current database connection.
func Run(ctx context.Context, production bool, args []string) (Outcome, error) {
	if !Enforced(production, args) {
		return Outcome{Skipped: true}, nil
	}

	role, found, err := CurrentRole(ctx)
	if err != nil || !found {
		slog.Warn("database role check: the role query failed or found no row; skipping")

		return Outcome{Unverified: true}, nil
	}

	verdict := Assess(role)
	if verdict == Warn {
		slog.Warn("the database role has BYPASSRLS or CREATEROLE; grant only the privileges the app needs (ADR 0076)")
	}

	return Outcome{Verdict: verdict}, nil
}

// CurrentRole reads the attributes of current_user; found is false when
// pg_roles has no row for it.
func CurrentRole(ctx context.Context) (RoleAttributes, bool, error) {
	rows, err := db.Select[RoleAttributes](ctx, `SELECT rolsuper, rolbypassrls, rolcreaterole, rolcreatedb
		FROM pg_roles WHERE rolname = current_user`)
	if err != nil || len(rows) == 0 {
		return RoleAttributes{}, false, err
	}

	return rows[0], true, nil
}
