package feature_test

import (
	"context"
	"fmt"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/domicilioapi"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestOpeningNeedsThePermissionTheConfirmationAndARepresentative(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.travelTo("2027-03-08T15:00:00Z")
	w.fake.SetItems([]map[string]any{domItem("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)})
	w.sync(domDate(2027, 3, 8))
	c := w.comm("C-1")
	showPath := fmt.Sprintf("%s/comunicacoes/%d", domPath, c.ID)
	wantText := "Atenção: ao abrir o conteúdo desta citação, será registrada ciência oficial no Domicílio Judicial Eletrônico em nome de Comercial Exemplo Ltda. / CNPJ 11.222.333/0001-81 usando seu CPF, iniciando o prazo processual. Confirma?"

	w.as(w.autonomous).Get(showPath).AssertInertia("Erp/Law/Domicilio/Communication").
		AssertProp("confirmation_text", wantText).AssertProp("content", nil)
	tests.AssertForbidden(t, w.as(w.supervised).PostJSON(showPath+"/abertura", map[string]any{"confirmed": true}))
	w.as(w.autonomous).PostJSON(showPath+"/abertura", map[string]any{"confirmed": false}).AssertInvalid("confirmed")
	w.as(w.admin).PostJSON(showPath+"/abertura", map[string]any{"confirmed": true}).AssertInvalid("confirmed")
	if w.fake.Openings() != 0 {
		t.Fatalf("openings = %d", w.fake.Openings())
	}
	assertDBCount(t, w.firmA.Client.Context(), "domicilio_openings", 0)
}

func TestOpeningACitationLogsTheCienciaAndCreatesTheDeadline(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.travelTo("2027-03-08T15:00:00Z")
	w.fake.SetItems([]map[string]any{domItem("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)})
	w.sync(domDate(2027, 3, 8))
	c := w.comm("C-1")
	openPath := fmt.Sprintf("%s/comunicacoes/%d/abertura", domPath, c.ID)

	wantDomRedirect(t, w.as(w.autonomous).PostJSON(openPath, map[string]any{"confirmed": true})).
		AssertSessionHas("status", "Ciência registrada e prazo criado.")
	assertOpeningCallAndLog(t, w, &c)
	assertCitationDeadlineCreated(t, w)
	w.as(w.autonomous).PostJSON(openPath, map[string]any{"confirmed": true}).AssertInvalid("confirmed")
	assertOpeningAppendOnly(t, w.firmA.Client.Context())
}

func assertOpeningCallAndLog(t *testing.T, w domicilioWorld, c *models.DomicilioCommunication) {
	t.Helper()
	expected := domicilioapi.FakeCall{Kind: domicilioapi.CallOpen, Process: "00012340320268260100", Communication: "C-1", OnBehalfOf: domCPF}
	found := false
	for _, call := range w.fake.Calls() {
		if call == expected {
			found = true
		}
	}
	opening, err := model.Query[models.DomicilioOpening]().First(w.firmA.Client.Context())
	if !found || err != nil || *opening.UserID != w.autonomous.User.ID || opening.CPF.Value != domCPF ||
		opening.CourtTimeZone != "America/Sao_Paulo" || !strings.HasPrefix(opening.CourtLocalAt, "2027-03-08T12:00:00") ||
		opening.ConfirmationText != models.DomicilioConfirmationText(&w.client, c) {
		t.Fatalf("opening = %+v, found=%v, err=%v", opening, found, err)
	}
}

func assertCitationDeadlineCreated(t *testing.T, w domicilioWorld) {
	t.Helper()
	rows := w.deadlines(w.caseA.ID)
	if len(rows) != 1 || *rows[0].TriggerKind != deadlines.ElectronicCitationConfirmed ||
		*rows[0].TriggerDate != domDate(2027, 3, 8) || rows[0].FatalDeadline != domDate(2027, 4, 6) {
		t.Fatalf("deadlines = %+v", rows)
	}
	c := w.comm("C-1")
	if *c.DeadlineID != rows[0].ID || c.OpenedContent() == nil || len(c.OpenedContent().Links) == 0 {
		t.Fatalf("comm = %+v", c)
	}
}

func assertOpeningAppendOnly(t *testing.T, ctx context.Context) {
	t.Helper()
	err := db.Transaction(ctx, func(tx context.Context) error {
		_, err := db.Exec(tx, "UPDATE domicilio_openings SET result = 'x'")
		return err
	})
	if err == nil {
		t.Fatal("UPDATE domicilio_openings must be refused by trigger")
	}
	err = db.Transaction(ctx, func(tx context.Context) error {
		_, err := db.Exec(tx, "DELETE FROM domicilio_openings")
		return err
	})
	if err == nil {
		t.Fatal("DELETE domicilio_openings must be refused by trigger")
	}
}

func TestAnOpeningPairedWithDJENMovesTheExistingDeadlineEarlier(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	w.travelTo("2027-03-08T15:00:00Z")
	djen := seedPairedDJENDeadline(t, w)
	w.fake.SetItems([]map[string]any{domItem("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 15)})
	w.sync(domDate(2027, 3, 8))
	c := w.comm("C-1")
	wantDomRedirect(t, w.as(w.autonomous).PostJSON(fmt.Sprintf("%s/comunicacoes/%d/abertura", domPath, c.ID), map[string]any{"confirmed": true}))
	rows := w.deadlines(w.caseA.ID)
	if len(rows) != 1 || rows[0].ID != djen.ID || rows[0].FatalDeadline != domDate(2027, 3, 31) || *w.comm("C-1").DeadlineID != djen.ID {
		t.Fatalf("deadlines = %+v, comm = %+v", rows, w.comm("C-1"))
	}
}

func seedPairedDJENDeadline(t *testing.T, w domicilioWorld) models.Deadline {
	t.Helper()
	pub := w.firmA.Publication(func(p *models.Publication) {
		p.LegalCaseID, p.Source, p.AvailabilityDate = &w.caseA.ID, "djen", domDate(2027, 3, 8)
	})
	djen, err := deadlinecalc.Create(w.firmA.Client.Context(), &w.caseA, nil, deadlinecalc.New{
		Title: "Prazo da publicação", AssigneeID: &w.autonomous.User.ID,
		Request: deadlines.Request{
			Kind: deadlines.Procedural, TriggerKind: deadlines.Availability, TriggerDate: domDate(2027, 3, 8),
			Length: 15, Unit: deadlines.BusinessDays, Court: deadlinecalc.CourtFor(nil, &w.caseA), SoftOffsetDays: 2,
		},
	})
	if err != nil || djen.FatalDeadline != domDate(2027, 4, 1) {
		t.Fatalf("djen = %+v, err = %v", djen, err)
	}
	link := models.PublicationDeadline{FirmID: w.firmA.Model.ID, PublicationID: pub.ID, DeadlineID: djen.ID}
	tests.Insert(t, w.firmA.Client, &link)

	return djen
}

func TestACommunicationOfASealedCaseFollowsTheCaseVisibility(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	if err := legalcase.Seal(w.firmA.Client.Context(), &w.caseA, w.admin.User.ID); err != nil {
		t.Fatal(err)
	}
	w.travelTo("2027-03-08T15:00:00Z")
	w.fake.SetItems([]map[string]any{domItem("C-1", "INTIMACAO", "2027-03-08T12:00:00Z", 5)})
	w.sync(domDate(2027, 3, 8))
	c := w.comm("C-1")
	if c.LegalCaseID == nil || *c.LegalCaseID != w.caseA.ID {
		t.Fatalf("comm not linked by blind index: %+v", c)
	}
	w.as(w.supervised).Get(fmt.Sprintf("%s/comunicacoes/%d", domPath, c.ID)).AssertNotFound()
	w.as(w.supervised).Get(domPath).AssertInertia("Erp/Law/Domicilio/Index").AssertPropMissing("communications.0")
	w.as(w.admin).Get(fmt.Sprintf("%s/comunicacoes/%d", domPath, c.ID)).AssertOK()
}

func TestRetentionDeletesCommunicationsFiveYearsAfterTheCaseIsArchived(t *testing.T) {
	t.Parallel()
	w := newDomicilioWorld(t)
	ctx := w.firmA.Client.Context()
	w.travelTo("2027-03-08T15:00:00Z")
	w.fake.SetItems([]map[string]any{domItem("C-1", "CITACAO", "2027-03-08T12:00:00Z", 15)})
	w.sync(domDate(2027, 3, 8))
	c := w.comm("C-1")
	wantDomRedirect(t, w.as(w.autonomous).PostJSON(fmt.Sprintf("%s/comunicacoes/%d/abertura", domPath, c.ID), map[string]any{"confirmed": true}))
	assertDBCount(t, ctx, "domicilio_openings", 1)
	archiveCaseAndAssertRetention(t, ctx, &w.caseA)
}

func archiveCaseAndAssertRetention(t *testing.T, ctx context.Context, c *models.LegalCase) {
	t.Helper()
	closed := domDate(2027, 3, 10)
	if err := model.Update(ctx, c, db.Values{"status": "archived", "closed_on": &closed}); err != nil {
		t.Fatal(err)
	}
	if r, err := domicilio.PurgeRetention(ctx, domDate(2032, 3, 10), nil, nil); err != nil || r.CommunicationsDeleted != 0 {
		t.Fatalf("day 5y got %+v, %v", r, err)
	}
	if r, err := domicilio.PurgeRetention(ctx, domDate(2032, 3, 11), nil, nil); err != nil || r.CommunicationsDeleted != 1 || r.OpeningsDeleted != 1 {
		t.Fatalf("after 5y got %+v, %v", r, err)
	}
	assertDBCount(t, ctx, "domicilio_communications", 0)
	assertDBCount(t, ctx, "domicilio_openings", 0)
}
