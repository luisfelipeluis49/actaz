package jobs

import (
	"context"
	"log/slog"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/queue"

	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/tjspcalendar"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// ImportTJSPCalendar imports current and next year TJSP holidays and
// suspensions as global suggestions (#25). Does nothing unless
// TJSP_CALENDAR_IMPORT_ENABLED=true.
type ImportTJSPCalendar struct{}

// JobName sets the stable queue job name.
func (ImportTJSPCalendar) JobName() string { return "calendar.tjsp_import" }

// JobOptions configures ImportTJSPCalendar.
func (ImportTJSPCalendar) JobOptions() queue.Options {
	return queue.Options{Tries: 1, Timeout: 10 * time.Minute}
}

// Handle runs the TJSP calendar importer for the current and next year.
func (ImportTJSPCalendar) Handle(ctx context.Context) error {
	cfg := services.From(ctx).Settings.TJSPCalendar
	year := date.Of(date.Now(ctx).In(zone.Location)).Year
	report, err := tjspcalendar.Import(ctx, cfg, []int{year, year + 1})
	if err != nil {
		return err
	}
	slog.InfoContext(ctx, "TJSP calendar import finished",
		"created", report.Created,
		"duplicates", report.Duplicates,
		"art_220_dropped", report.Art220Dropped,
		"unparseable", report.Unparseable,
	)

	return nil
}
