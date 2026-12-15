package jobs

import (
	"context"
	"log/slog"
	"time"

	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/processmonitoring"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
)

// SweepProcessMonitors runs the daily court-movement sweep (#70, ADR 0073).
type SweepProcessMonitors struct{}

// JobName sets the stable queue job name.
func (SweepProcessMonitors) JobName() string { return "process_monitoring.sweep" }

// JobOptions configures SweepProcessMonitors with tries=1 so retries don't burn provider quota.
func (SweepProcessMonitors) JobOptions() queue.Options {
	return queue.Options{Tries: 1, Timeout: 90 * time.Minute}
}

// Handle runs the sweep when ProcessDataSource is configured.
func (SweepProcessMonitors) Handle(ctx context.Context) error {
	s := services.From(ctx)
	if s.ProcessDataSource == nil {
		return nil
	}
	report, err := processmonitoring.Sweep(ctx, s.ProcessDataSource, processmonitoringapi.SharedLimiter())
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "process monitoring sweep finished",
		"checked", report.Checked, "failed", report.Failed,
		"new_movements", report.NewMovements, "notified", report.Notified,
		"rate_limited", report.RateLimited)

	return nil
}
