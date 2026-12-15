package feature_test

import (
	"net/url"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/obligations"
	"github.com/luisfelipeluis49/actaz/tests"
)

const obligationsPath = "/erp/juridico/vencimentos"

var defaultObligationLeads = []int64{1, 7, 15, 30}

type obNotifRow struct {
	Title string `db:"title"`
	Body  string `db:"body"`
}

func obDate(t testing.TB, text string) date.Date {
	t.Helper()

	d, err := date.Parse(text)
	if err != nil {
		t.Fatalf("parse date %q: %v", text, err)
	}

	return d
}

func obNoon(t testing.TB, day string) time.Time {
	t.Helper()

	parsed, err := time.Parse(time.RFC3339, day+"T15:00:00Z")
	if err != nil {
		t.Fatalf("parse time %q: %v", day, err)
	}

	return parsed
}

func addObligation(t testing.TB, firm *tests.Firm, actor *tests.Member, title, due string, respID, caseID *int64) int64 {
	t.Helper()

	notes := "Observação interna"
	id, err := obligations.Create(firm.Client.Context(), firm.Model.ID, actor.User.ID, obligations.NewObligation{
		Kind: models.KindValidadeProcuracao, Title: title, Notes: &notes,
		LegalCaseID: caseID, DueOn: obDate(t, due),
		RecurrenceKind: models.RecurrenceNone, LeadDays: defaultObligationLeads,
		ResponsibleUserID: respID,
	})
	if err != nil {
		t.Fatalf("create obligation %q: %v", title, err)
	}

	return id
}

func obNotifications(t testing.TB, client *laraveltest.Client, userID int64) []obNotifRow {
	t.Helper()

	rows, err := db.Select[obNotifRow](client.Context(),
		"SELECT title, body FROM in_app_notifications WHERE user_id = ? ORDER BY id", userID)
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

func obSweepAt(t testing.TB, client *laraveltest.Client, day string) obligations.SweepReport {
	t.Helper()

	report, err := obligations.Sweep(client.Context(), obNoon(t, day))
	if err != nil {
		t.Fatalf("sweep %s: %v", day, err)
	}

	return report
}

func suspendFirmMember(t testing.TB, firm *tests.Firm, member *tests.Member) {
	t.Helper()

	_, err := db.Exec(firm.Client.Context(),
		"UPDATE firm_user SET active = false, status = 'suspenso' WHERE firm_id = ? AND user_id = ?",
		firm.Model.ID, member.User.ID)
	if err != nil {
		t.Fatal(err)
	}
}

func obCreateForm(title, due string) url.Values {
	return url.Values{
		"kind":                     {models.KindValidadeProcuracao},
		"title":                    {title},
		"notes":                    {""},
		"due_on":                   {due},
		"recurrence_kind":          {models.RecurrenceNone},
		"recurrence_interval_days": {""},
		"recurrence_ends_on":       {""},
		"lead_days":                {models.DefaultLeadDays},
		"legal_case_id":            {""},
	}
}
