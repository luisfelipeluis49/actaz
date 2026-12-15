package jobs

import (
	"context"
	"log/slog"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// SyncDomicilio lists communications (metadata only) for every ready client
// company and evaluates J4/J5 (#82). Off by default (DOMICILIO_SYNC_ENABLED).
type SyncDomicilio struct{}

// JobName sets the stable queue job name.
func (SyncDomicilio) JobName() string { return "domicilio.sync" }

// JobOptions configures SyncDomicilio.
func (SyncDomicilio) JobOptions() queue.Options {
	return queue.Options{Tries: 1, Timeout: 10 * time.Minute}
}

// Handle runs SyncAll when DOMICILIO_SYNC_ENABLED is true.
func (SyncDomicilio) Handle(ctx context.Context) error {
	s := services.From(ctx)
	if !s.Settings.Domicilio.SyncEnabled {
		return nil
	}
	today := date.Of(date.Now(ctx).In(zone.Location))
	summary, err := domicilio.SyncAll(ctx, s.DomicilioAPI, today)
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "Domicilio sync finished", "clients", summary.Clients, "new", summary.New)

	return nil
}
