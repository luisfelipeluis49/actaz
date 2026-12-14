// Package jobs holds queued background jobs.
package jobs

import (
	"context"
	"log/slog"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// CheckTribunalFreshness fetches DJEN's tribunal list and upserts djen_tribunals
// (#90). Runs only when DJEN_IMPORT_ENABLED and DJEN_FRESHNESS_ENABLED are true.
type CheckTribunalFreshness struct{}

// JobName sets the stable queue job name.
func (CheckTribunalFreshness) JobName() string { return "publications.tribunal_freshness" }

// JobOptions configures CheckTribunalFreshness.
func (CheckTribunalFreshness) JobOptions() queue.Options {
	return queue.Options{Tries: 1, Timeout: 10 * time.Minute}
}

// Handle fetches and stores DJEN's tribunal freshness list.
func (CheckTribunalFreshness) Handle(ctx context.Context) error {
	cfg := services.From(ctx).Settings.Djen
	if !cfg.ImportEnabled || !cfg.FreshnessEnabled {
		return nil
	}
	statuses, err := publications.FetchStatuses(ctx, cfg.BaseURL, publications.DJENLimiter())
	if err != nil {
		slog.WarnContext(ctx, "DJEN tribunal freshness check failed", "error", err)
		return nil
	}
	stored, err := publications.StoreStatuses(ctx, statuses, time.Now().UTC())
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "DJEN tribunal freshness check finished", "tribunals", stored)

	return nil
}

// ReconcileCadernos reconciles the previous business day's DJEN cadernos
// (#89). Runs only when DJEN_IMPORT_ENABLED and DJEN_CADERNO_ENABLED are true.
type ReconcileCadernos struct{}

// JobName sets the stable queue job name.
func (ReconcileCadernos) JobName() string { return "publications.caderno_reconciliation" }

// JobOptions configures ReconcileCadernos.
func (ReconcileCadernos) JobOptions() queue.Options {
	return queue.Options{Tries: 1, Timeout: 180 * time.Minute}
}

// Handle downloads, scans, and reconciles missed DJEN publications.
func (ReconcileCadernos) Handle(ctx context.Context) error {
	cfg := services.From(ctx).Settings.Djen
	if !cfg.ImportEnabled || !cfg.CadernoEnabled {
		return nil
	}
	today := date.Of(date.Now(ctx).In(zone.Location))
	day := publications.RecheckStart(today, 1)
	source := publications.NewDJENCadernoSource(cfg.BaseURL, publications.DJENLimiter())
	summary, err := publications.ReconcileAll(ctx, source, day)
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "DJEN caderno reconciliation finished", "tribunals", summary.Tribunals, "runs", summary.Runs, "missed", summary.Missed)

	return nil
}
