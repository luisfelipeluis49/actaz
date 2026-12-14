// Package publicationimport is the daily DJEN import (#27): after 03:00
// America/Sao_Paulo, when DJEN's daily batches are ready (spike 0007: "Os
// cadernos do dia atual são disponibilizados a partir das 03:00").
package publicationimport

import (
	"context"
	"time"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// ImportHour is the local hour of the run. The scheduler works in UTC, so the
// schedule asks IsImportHour.
const ImportHour = 3

// IsImportHour tells whether now falls in the 03:00 hour in São Paulo.
func IsImportHour(now time.Time) bool { return now.In(zone.Location).Hour() == ImportHour }

// Run imports for every firm, through the process-wide DJEN rate limiter. It
// does nothing when the import is switched off. A single try: the next day's run
// re-checks the last business days anyway, and a retry would only spend the rate
// budget again. ran is false when the import is off.
func Run(ctx context.Context, cfg config.Djen, source publications.Source, now time.Time) (summary publications.Summary, ran bool, err error) {
	if !cfg.ImportEnabled {
		return publications.Summary{}, false, nil
	}
	local := now.In(zone.Location)
	plan := publications.DailyPlan(date.Of(local), local.Weekday() == time.Monday)
	summary, err = publications.ImportAllFirms(ctx, source, plan)

	return summary, true, err
}
