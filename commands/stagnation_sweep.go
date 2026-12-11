package commands

import (
	"context"

	"go.laravel.com/console"
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/services/stagnation"
)

// StagnationSweep is `stagnation:sweep`, the daily stagnation job (#31, #106):
// it opens, refreshes and resolves the alerts of every firm. It is idempotent,
// so running it twice on the same day changes nothing.
type StagnationSweep struct{}

func (StagnationSweep) Name() string { return "stagnation:sweep" }

func (StagnationSweep) Description() string {
	return "Open, refresh and resolve the stagnation alerts of every firm"
}

func (StagnationSweep) Run(ctx context.Context, out *console.Console) error {
	report, err := stagnation.Sweep(ctx, date.Now(ctx))
	if err != nil {
		return err
	}
	out.Linef("stagnation sweep: opened %d, refreshed %d, resolved %d, suppressed %d",
		report.Opened, report.Refreshed, report.Resolved, report.Suppressed)

	return nil
}
