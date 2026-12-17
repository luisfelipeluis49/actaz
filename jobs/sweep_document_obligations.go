package jobs

import (
	"context"
	"log/slog"

	"go.laravel.com/date"
	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/services/obligations"
	"github.com/luisfelipeluis49/actaz/services/signing"
)

// SweepDocumentObligations is the daily job (#68, ADR 0067) that creates due
// in-app notifications for open obligations and sweeps stale sending signature requests.
type SweepDocumentObligations struct{}

// JobName sets the stable queue job name.
func (SweepDocumentObligations) JobName() string { return "document_obligations.sweep" }

// JobOptions configures SweepDocumentObligations.
func (SweepDocumentObligations) JobOptions() queue.Options { return queue.Options{Tries: 1} }

// Handle runs the document obligation sweep at the current clock time.
func (SweepDocumentObligations) Handle(ctx context.Context) error {
	report, err := obligations.Sweep(ctx, date.Now(ctx))
	if err != nil {
		return err
	}
	staleSignatures, err := signing.SweepStaleSending(ctx)
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "document obligation sweep finished",
		"claimed", report.Claimed, "notified", report.Notified, "stale_signatures", staleSignatures)

	return nil
}
