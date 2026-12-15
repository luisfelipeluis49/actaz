package jobs

import (
	"context"
	"log/slog"

	"go.laravel.com/date"
	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
)

// SweepFollowUps is the hourly job (#36, ADR 0024) that marks due follow-ups
// and cancels stale ones.
type SweepFollowUps struct{}

// JobName sets the stable queue job name.
func (SweepFollowUps) JobName() string { return "follow_ups.sweep" }

// JobOptions configures SweepFollowUps.
func (SweepFollowUps) JobOptions() queue.Options { return queue.Options{Tries: 1} }

// Handle runs the follow-up sweep at the current clock time.
func (SweepFollowUps) Handle(ctx context.Context) error {
	report, err := crmfollowups.Sweep(ctx, date.Now(ctx))
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "follow-up sweep finished", "due", report.Due, "cancelled", report.Cancelled)

	return nil
}
