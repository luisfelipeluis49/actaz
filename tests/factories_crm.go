package tests

import (
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// Contact creates a lead of the firm; change adjusts it before the insert.
func (f *Firm) Contact(change ...func(*models.Contact)) models.Contact {
	f.T.Helper()

	email := Unique("contato") + "@example.test"
	row := models.Contact{
		FirmID: f.Model.ID, ContactType: models.ContactLead, Status: models.ContactNew, Source: models.SourceManual,
		Name: Unique("Contato"), Email: &email,
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}

// Stage returns the firm's stage of the given name, created by the database
// triggers when the firm was created.
func (f *Firm) Stage(name string) models.FunnelStage {
	f.T.Helper()

	stage, err := model.Query[models.FunnelStage]().
		WhereEq("firm_id", f.Model.ID).WhereEq("name", name).First(f.Client.Context())
	if err != nil {
		f.T.Fatalf("stage %q: %v", name, err)
	}

	return stage
}

// FirstOpenStage is the leftmost open stage of the firm's funnel. Tests that
// only need "a stage" use it so they do not depend on the seeded stage names.
func (f *Firm) FirstOpenStage() models.FunnelStage {
	f.T.Helper()

	stage, err := model.Query[models.FunnelStage]().
		WhereEq("firm_id", f.Model.ID).WhereEq("kind", models.StageOpen).
		OrderBy("position").First(f.Client.Context())
	if err != nil {
		f.T.Fatalf("first open stage: %v", err)
	}

	return stage
}

// Opportunity opens a card for the contact in the firm's first open stage.
func (f *Firm) Opportunity(contact models.Contact, change ...func(*models.Opportunity)) models.Opportunity {
	f.T.Helper()

	row := models.Opportunity{
		FirmID: f.Model.ID, ContactID: contact.ID, StageID: f.FirstOpenStage().ID, Title: Unique("Atendimento"),
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}
