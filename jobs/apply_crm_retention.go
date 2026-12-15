package jobs

import (
	"context"
	"log/slog"

	"go.laravel.com/date"
	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// ApplyCrmRetention is the daily job that erases due leads, anonymizes due
// closed clients, and purges expired ex-lead conflict records.
type ApplyCrmRetention struct{}

// JobName sets the stable queue job name.
func (ApplyCrmRetention) JobName() string { return "crm_retention.apply" }

// JobOptions configures ApplyCrmRetention.
func (ApplyCrmRetention) JobOptions() queue.Options { return queue.Options{Tries: 1} }

// Handle runs the CRM retention sweep for today in America/Sao_Paulo.
func (ApplyCrmRetention) Handle(ctx context.Context) error {
	today := date.Of(date.Now(ctx).In(zone.Location))
	processed, err := crmretention.Sweep(ctx, today)
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "crm retention sweep finished", "processed", processed)

	return nil
}
