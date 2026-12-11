package tests

import (
	"go.laravel.com/crypt"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// Case creates an open judicial case of the firm; change adjusts it before the
// insert. A sealed case is made with SealedCase, which goes through the same
// service as the application.
func (f *Firm) Case(change ...func(*models.LegalCase)) models.LegalCase {
	f.T.Helper()

	row := models.LegalCase{
		FirmID: f.Model.ID, Title: Unique("Ação"), Status: "active", CaseType: models.CaseTypeJudicial,
		ConfidentialityLevel: models.LevelNormal, Currency: "BRL",
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}

// SealedCase creates a case and seals it as the actor: the text is encrypted and
// the actor and the responsible lawyer are on the allow-list.
func (f *Firm) SealedCase(actor *Member, change ...func(*models.LegalCase)) models.LegalCase {
	f.T.Helper()

	row := f.Case(change...)
	if err := legalcase.Seal(f.Client.Context(), &row, actor.User.ID); err != nil {
		f.T.Fatalf("sealing a case: %v", err)
	}

	return row
}

// Credential creates a court portal credential of the firm.
func (f *Firm) Credential(login, password, notes string, change ...func(*models.CourtCredential)) models.CourtCredential {
	f.T.Helper()

	row := models.CourtCredential{
		FirmID: f.Model.ID, PortalName: "e-SAJ TJSP", Login: crypt.Encrypted[string]{Value: login},
		Password: crypt.Encrypted[string]{Value: password},
	}
	if notes != "" {
		row.Notes = &crypt.Encrypted[string]{Value: notes}
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}
