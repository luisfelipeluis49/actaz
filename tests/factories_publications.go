package tests

import (
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// Publication creates an unmatched fake-source publication of the firm, from
// 2026-12-01; change adjusts it before the insert.
func (f *Firm) Publication(change ...func(*models.Publication)) models.Publication {
	f.T.Helper()

	now := time.Now().UTC()
	row := models.Publication{
		FirmID: f.Model.ID, Source: "fake", SourceID: Unique("pub"), Tribunal: "TJSP", AvailabilityDate: date.Date{Year: 2026, Month: 12, Day: 1},
		RawText: "<p>Intimação de teste.</p>", RawPayload: db.JSON[map[string]any]{V: map[string]any{}}, ContentSHA256: "0000000000000000000000000000000000000000000000000000000000000000",
		Status: models.PublicationUnmatched, FirstSeenAt: now, LastSeenAt: now,
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}
