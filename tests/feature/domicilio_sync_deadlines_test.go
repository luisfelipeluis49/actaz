package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/domicilioapi"
)

func TestTheListingStoresMetadataOnlyAndNeverOpens(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.travelTo("2027-03-08T15:00:00Z")
	w.fake.SetItems([]map[string]any{domItem("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)})
	w.sync(domDate(2027, 3, 8))

	c := w.comm("C-1")
	if c.LegalCaseID == nil || *c.LegalCaseID != w.caseA.ID || c.SentOn != domDate(2027, 3, 8) || c.Content != nil || w.fake.Openings() != 0 {
		t.Fatalf("unexpected listed comm = %+v, openings = %d", c, w.fake.Openings())
	}
	assertListingPrivacyAndDedup(t, w)
}

func assertListingPrivacyAndDedup(t *testing.T, w domicilioWorld) {
	t.Helper()
	ctx := w.firmA.Client.Context()
	assertTableLacks(t, ctx, "SELECT coalesce(string_agg(source_process, ' | '), '') AS v FROM domicilio_communications", "00012340320268260100")
	assertTableLacks(t, ctx, "SELECT coalesce(string_agg(row_to_json(m)::text, ' | '), '') AS v FROM domicilio_communications m", "tribunal.invalid")
	assertTableLacks(t, ctx, "SELECT coalesce(string_agg(row_to_json(m)::text, ' | '), '') AS v FROM domicilio_communications m", "Parte Contrária")
	assertListCallsOnly(t, w)
	w.sync(domDate(2027, 3, 8))
	assertDBCount(t, ctx, "domicilio_communications", 1)
	if err := model.Update(ctx, &w.client, db.Values{"dpa_signed_on": nil}); err != nil {
		t.Fatal(err)
	}
	before := len(w.fake.Calls())
	w.sync(domDate(2027, 3, 9))
	if len(w.fake.Calls()) != before {
		t.Fatalf("client without checklist made %d new calls", len(w.fake.Calls())-before)
	}
}

func assertListCallsOnly(t *testing.T, w domicilioWorld) {
	t.Helper()
	for _, call := range w.fake.Calls() {
		if call.Kind == domicilioapi.CallOpen || call.OnBehalfOf != domCPF {
			t.Fatalf("unexpected call %+v", call)
		}
	}
}

func TestAnUnopenedIntimationGetsTheTacitDeadline(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.fake.SetItems([]map[string]any{domItem("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)})
	w.travelTo("2027-03-18T15:00:00Z")
	w.sync(domDate(2027, 3, 18))
	if len(w.deadlines(w.caseA.ID)) != 0 {
		t.Fatal("day 10 must still be waiting")
	}
	w.travelTo("2027-03-19T15:00:00Z")
	w.sync(domDate(2027, 3, 19))
	rows := w.deadlines(w.caseA.ID)
	if len(rows) != 1 || *rows[0].TriggerKind != deadlines.TacitElectronic || rows[0].FatalDeadline != domDate(2027, 3, 29) {
		t.Fatalf("deadlines = %+v", rows)
	}
	c := w.comm("C-1")
	if c.Outcome != models.DomicilioOutcomeDeadline || *c.DeadlineID != rows[0].ID || w.fake.Openings() != 0 {
		t.Fatalf("comm = %+v, openings = %d", c, w.fake.Openings())
	}
}

func TestAPrivateCitationNotConfirmedRaisesTheAlertAndNoDeadline(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.fake.SetItems([]map[string]any{domItem("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)})
	w.travelTo("2027-03-11T15:00:00Z")
	w.sync(domDate(2027, 3, 11))
	if w.comm("C-1").AlertKind != nil {
		t.Fatal("3rd business day must not alert")
	}
	w.travelTo("2027-03-12T15:00:00Z")
	w.sync(domDate(2027, 3, 12))
	c := w.comm("C-1")
	if c.Outcome != models.DomicilioOutcomeCitationNotConfirmed || *c.AlertKind != "citation_not_confirmed" || *c.SuggestedTaskDueOn != domDate(2027, 3, 16) || len(w.deadlines(w.caseA.ID)) != 0 {
		t.Fatalf("comm = %+v, deadlines = %+v", c, w.deadlines(w.caseA.ID))
	}
	wantDomRedirect(t, w.as(w.autonomous).Post(fmt.Sprintf("%s/comunicacoes/%d/tarefa", domPath, c.ID), nil))
	assertJustaCausaTaskCreated(t, w)
}

func assertJustaCausaTaskCreated(t *testing.T, w domicilioWorld) {
	t.Helper()
	task, err := model.Query[models.Task]().WhereEq("legal_case_id", w.caseA.ID).First(w.firmA.Client.Context())
	if err != nil || task.Title != domicilio.JustificationTaskTitle || *task.DueOn != domDate(2027, 3, 16) {
		t.Fatalf("task = %+v, err = %v", task, err)
	}
}

func TestACitationConfirmedLateInThePortalStillGetsItsDeadline(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.fake.SetItems([]map[string]any{domItem("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)})
	w.travelTo("2027-03-12T15:00:00Z")
	w.sync(domDate(2027, 3, 12))
	if w.comm("C-1").Outcome != models.DomicilioOutcomeCitationNotConfirmed {
		t.Fatal("expected citation_not_confirmed")
	}
	confirmed := domItem("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)
	confirmed["status"], confirmed["dataCiente"] = "CIENTE", "2027-03-15T13:00:00Z"
	w.fake.SetItems([]map[string]any{confirmed})
	w.travelTo("2027-03-15T16:00:00Z")
	w.sync(domDate(2027, 3, 15))
	assertLateConfirmedCitation(t, w)
}

func assertLateConfirmedCitation(t *testing.T, w domicilioWorld) {
	t.Helper()
	rows := w.deadlines(w.caseA.ID)
	if len(rows) != 1 || *rows[0].TriggerKind != deadlines.ElectronicCitationConfirmed || *rows[0].TriggerDate != domDate(2027, 3, 15) || rows[0].FatalDeadline != domDate(2027, 4, 13) {
		t.Fatalf("deadlines = %+v", rows)
	}
	if c := w.comm("C-1"); c.Outcome != models.DomicilioOutcomeDeadline || *c.AlertKind != "citation_not_confirmed" || w.fake.Openings() != 0 {
		t.Fatalf("comm = %+v", c)
	}
}

func TestAPublicEntityCitationGetsTheTacitDeadline(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	if err := model.Update(w.firmA.Client.Context(), &w.client, db.Values{"legal_nature": models.DomicilioNaturePublic}); err != nil {
		t.Fatal(err)
	}
	w.fake.SetItems([]map[string]any{domItem("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)})
	w.travelTo("2027-03-19T15:00:00Z")
	w.sync(domDate(2027, 3, 19))
	rows := w.deadlines(w.caseA.ID)
	if len(rows) != 1 || *rows[0].TriggerKind != deadlines.TacitElectronic || rows[0].FatalDeadline != domDate(2027, 4, 12) {
		t.Fatalf("deadlines = %+v", rows)
	}
}
