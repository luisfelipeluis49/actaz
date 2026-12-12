package tests

import (
	"time"

	"github.com/luisfelipeluis49/actaz/models"
)

// Hearing creates a scheduled virtual conciliation a week from now on the case;
// change adjusts it before the insert.
func (f *Firm) Hearing(legalCaseID int64, change ...func(*models.Hearing)) models.Hearing {
	f.T.Helper()

	link := "https://videoconferencia.example.jus.br/sala/1"
	row := models.Hearing{
		FirmID: f.Model.ID, LegalCaseID: legalCaseID, HearingType: models.HearingConciliation,
		StartsAt: time.Now().Add(7 * 24 * time.Hour).UTC(), Mode: "virtual", Link: &link, Status: "scheduled",
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}

// Examination creates an expert examination with no dates on the case; change
// adjusts it before the insert.
func (f *Firm) Examination(legalCaseID int64, change ...func(*models.ExpertExamination)) models.ExpertExamination {
	f.T.Helper()

	row := models.ExpertExamination{
		FirmID: f.Model.ID, LegalCaseID: legalCaseID, ExpertName: Unique("Perito"), Currency: "BRL", Status: "appointed",
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}
