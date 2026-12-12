package commands

import (
	"context"

	"go.laravel.com/console"
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/publicationimport"
	"github.com/luisfelipeluis49/actaz/support/publications"
)

// PublicationsImport is `publications:import`, the daily DJEN import (#27). The
// scheduler (PLATFORM wave) runs it when publicationimport.IsImportHour.
type PublicationsImport struct{}

func (PublicationsImport) Name() string { return "publications:import" }

func (PublicationsImport) Description() string {
	return "Import the court publications of every firm from DJEN"
}

func (PublicationsImport) Run(ctx context.Context, out *console.Console) error {
	cfg := services.From(ctx).Settings.Djen
	summary, ran, err := publicationimport.Run(ctx, cfg, publications.NewDJEN(cfg.BaseURL), date.Now(ctx))
	if err != nil {
		return err
	}
	if !ran {
		out.Line("publications import: switched off (DJEN_IMPORT_ENABLED)")

		return nil
	}
	out.Linef("publications import: %d queries, %d failed, %d kept, %d new",
		summary.Queries, summary.FailedQueries, summary.ItemsKept, summary.ItemsNew)

	return nil
}
