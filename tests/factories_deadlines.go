package tests

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
)

// Deadline creates an open procedural deadline of the firm on the case, without
// engine inputs (like a row stored before the engine); change adjusts it before
// the insert.
func (f *Firm) Deadline(legalCaseID int64, change ...func(*models.Deadline)) models.Deadline {
	f.T.Helper()

	row := models.Deadline{
		FirmID: f.Model.ID, LegalCaseID: legalCaseID, Kind: "procedural", Title: Unique("Prazo"),
		SoftDeadline: date.Date{Year: 2026, Month: 12, Day: 1}, FatalDeadline: date.Date{Year: 2026, Month: 12, Day: 10},
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}
