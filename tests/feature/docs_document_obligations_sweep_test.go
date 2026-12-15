package feature_test

import (
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestObligationSweepSendsEachSlotOnceAndRetrySendsNothing(t *testing.T) {
	firm := tests.NewFirm(t)
	admin, autonomo := firm.Admin(), firm.Lawyer()
	if id := addObligation(t, firm, admin, "Procuração do cliente Silva", "2027-03-10", &autonomo.User.ID, nil); id <= 0 {
		t.Fatalf("expected positive id, got %d", id)
	}
	if first := obSweepAt(t, firm.Client, "2027-03-03"); first.Claimed != 1 {
		t.Fatalf("claimed %d, want 1", first.Claimed)
	}
	if retry := obSweepAt(t, firm.Client, "2027-03-03"); retry.Claimed != 0 || retry.Notified != 0 {
		t.Fatalf("expected retry to send nothing, got %+v", retry)
	}
	if got := len(obNotifications(t, firm.Client, autonomo.User.ID)); got != 1 {
		t.Fatalf("got %d notifications, want 1", got)
	}
	obSweepAt(t, firm.Client, "2027-03-09")
	if got := len(obNotifications(t, firm.Client, autonomo.User.ID)); got != 2 {
		t.Fatalf("got %d notifications after 1-day slot, want 2", got)
	}
}

func TestObligationClaimTakenByAnotherWorkerBlocksSend(t *testing.T) {
	firm := tests.NewFirm(t)
	admin, autonomo := firm.Admin(), firm.Lawyer()
	id := addObligation(t, firm, admin, "Certidão trabalhista", "2027-03-10", &autonomo.User.ID, nil)
	_, err := db.Exec(firm.Client.Context(), `INSERT INTO document_obligation_alerts
		(firm_id, obligation_id, due_on, slot, recipient_count) VALUES (?, ?, ?, 7, 1)`,
		firm.Model.ID, id, obDate(t, "2027-03-10"))
	if err != nil {
		t.Fatal(err)
	}
	report := obSweepAt(t, firm.Client, "2027-03-03")
	if report.Claimed != 0 || len(obNotifications(t, firm.Client, autonomo.User.ID)) != 0 {
		t.Fatalf("expected blocked send, got %+v", report)
	}
}

func TestObligationOverdueAlertsRepeatWeeklyUntilClosed(t *testing.T) {
	firm := tests.NewFirm(t)
	admin, autonomo := firm.Admin(), firm.Lawyer()
	addObligation(t, firm, admin, "Entrega de declaração", "2027-03-10", &autonomo.User.ID, nil)

	if got := obSweepAt(t, firm.Client, "2027-03-11").Claimed; got != 1 {
		t.Fatalf("first overdue day: claimed %d, want 1", got)
	}
	if got := obSweepAt(t, firm.Client, "2027-03-17").Claimed; got != 0 {
		t.Fatalf("same week: claimed %d, want 0", got)
	}
	if got := obSweepAt(t, firm.Client, "2027-03-18").Claimed; got != 1 {
		t.Fatalf("second week: claimed %d, want 1", got)
	}
	if got := len(obNotifications(t, firm.Client, autonomo.User.ID)); got != 2 {
		t.Fatalf("got %d notifications, want 2", got)
	}
}

func TestObligationNotificationsNeverCarryTitleOrNotes(t *testing.T) {
	firm := tests.NewFirm(t)
	admin, autonomo := firm.Admin(), firm.Lawyer()
	addObligation(t, firm, admin, "Segredo da procuração XPTO", "2027-03-10", &autonomo.User.ID, nil)
	obSweepAt(t, firm.Client, "2027-03-09")

	rows := obNotifications(t, firm.Client, autonomo.User.ID)
	if len(rows) != 1 {
		t.Fatalf("got %d notifications, want 1", len(rows))
	}
	for _, row := range rows {
		if strings.Contains(row.Title, "XPTO") || strings.Contains(row.Body, "XPTO") {
			t.Fatalf("notification leaked title: %+v", row)
		}
		if strings.Contains(row.Body, "Observação interna") || !strings.Contains(row.Body, "10/03/2027") {
			t.Fatalf("unexpected notification body: %+v", row)
		}
	}
}

func TestSuspendedResponsibleMemberHandsAlertToAdmins(t *testing.T) {
	firm := tests.NewFirm(t)
	admin, colab := firm.Admin(), firm.Staff()
	addObligation(t, firm, admin, "Licença municipal", "2027-03-10", &colab.User.ID, nil)
	suspendFirmMember(t, firm, colab)
	obSweepAt(t, firm.Client, "2027-03-09")

	if got := len(obNotifications(t, firm.Client, colab.User.ID)); got != 0 {
		t.Fatalf("suspended member notified: %d", got)
	}
	adminRows := obNotifications(t, firm.Client, admin.User.ID)
	if len(adminRows) != 1 || !strings.HasPrefix(adminRows[0].Title, "Vencimento sem responsável ativo") {
		t.Fatalf("expected admin fallback notification, got %+v", adminRows)
	}
}

func TestMembersWhoCannotSeeSigilosoCaseAreNotNotified(t *testing.T) {
	firm := tests.NewFirm(t)
	admin, autonomo, colab := firm.Admin(), firm.Lawyer(), firm.Staff()
	sealed := firm.Case(func(c *models.LegalCase) {
		c.Title, c.IsSealed, c.StrictSeal, c.ResponsibleUserID = "Processo sigiloso de teste", true, true, &autonomo.User.ID
	})
	addObligation(t, firm, admin, "Obrigação do processo sigiloso", "2027-03-10", &autonomo.User.ID, &sealed.ID)
	obSweepAt(t, firm.Client, "2027-03-09")

	for _, member := range []*tests.Member{autonomo, colab} {
		for _, row := range obNotifications(t, firm.Client, member.User.ID) {
			if strings.Contains(row.Title, "sigiloso") || strings.Contains(row.Body, "sigiloso") {
				t.Fatalf("leaked sigiloso to %d: %+v", member.User.ID, row)
			}
		}
	}
	if got := len(obNotifications(t, firm.Client, autonomo.User.ID)); got != 0 {
		t.Fatalf("autonomo should not be notified on strict-seal case, got %d", got)
	}
}
