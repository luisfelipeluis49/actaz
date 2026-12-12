package feature_test

import (
	"fmt"
	"maps"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	hearingsPath     = "/erp/juridico/audiencias"
	examinationsPath = "/erp/juridico/pericias"
	courtEventsPage  = "/erp/juridico/audiencias-pericias"
)

// hearingBody is the dialog of the Rust tests: 23:30 in São Paulo on 10/12/2026.
func hearingBody(caseID int64) map[string]any {
	return map[string]any{
		"legal_case_id": caseID, "hearing_type": "conciliation", "starts_at": "2026-12-10T23:30", "ends_at": "2026-12-11T00:30",
		"mode": "virtual", "link": "https://videoconferencia.example.jus.br/sala/42", "status": "scheduled",
	}
}

func examinationBody(caseID int64) map[string]any {
	return map[string]any{
		"legal_case_id": caseID, "expert_name": "Dra. Perita Exemplo", "specialty": "Engenharia civil",
		"appointment_order_date": "2026-12-01", "examination_at": "2026-12-15T14:00",
		"examination_place": "Rua Exemplo, 100 — São Paulo/SP", "report_due_on": "2027-02-10",
		"assistant_expert_name": "Assistente Exemplo", "fee": "R$ 1.234,56", "status": "scheduled",
	}
}

// override copies a body with other values; a nil value removes the key.
func override(body map[string]any, changes map[string]any) map[string]any {
	out := maps.Clone(body)
	for key, value := range changes {
		if value == nil {
			delete(out, key)
			continue
		}
		out[key] = value
	}

	return out
}

// wantSaved checks the redirect a saved dialog answers with.
func wantSaved(t testing.TB, res *webtest.Response) {
	t.Helper()

	if res.Status != 302 && res.Status != 303 {
		t.Fatalf("status %d, want a redirect: %.300s", res.Status, res.Body)
	}
}

func onlyHearing(t testing.TB, firm *tests.Firm, caseID int64) models.Hearing {
	t.Helper()

	row, err := model.Query[models.Hearing]().WhereEq("legal_case_id", caseID).OrderByDesc("id").First(firm.Client.Context())
	if err != nil {
		t.Fatalf("no hearing stored: %v", err)
	}

	return row
}

func onlyExamination(t testing.TB, firm *tests.Firm, caseID int64) models.ExpertExamination {
	t.Helper()

	row, err := model.Query[models.ExpertExamination]().WhereEq("legal_case_id", caseID).OrderByDesc("id").First(firm.Client.Context())
	if err != nil {
		t.Fatalf("no expert examination stored: %v", err)
	}

	return row
}

// actionsFor lists the audit actions of a record, oldest first.
func actionsFor(t testing.TB, firm *tests.Firm, subject string, id int64) []string {
	t.Helper()

	rows, err := model.Query[models.ActivityLog]().WhereEq("subject_type", subject).WhereEq("subject_id", id).OrderBy("id").Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	actions := make([]string, 0, len(rows))
	for _, row := range rows {
		actions = append(actions, row.Action)
	}

	return actions
}

func wantActions(t testing.TB, got []string, want ...string) {
	t.Helper()

	if fmt.Sprint(got) != fmt.Sprint(want) {
		t.Fatalf("audit actions %v, want %v", got, want)
	}
}

// courtLogs maps each audit action of a record to its metadata.
func courtLogs(t testing.TB, firm *tests.Firm, subject string, id int64) map[string]map[string]any {
	t.Helper()

	rows, err := model.Query[models.ActivityLog]().WhereEq("subject_type", subject).WhereEq("subject_id", id).OrderBy("id").Get(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	logs := make(map[string]map[string]any, len(rows))
	for _, row := range rows {
		logs[row.Action] = row.Metadata.V
	}

	return logs
}

// wantNone checks that a table holds no row of the firm.
func wantNone(t testing.TB, w calendarWorld, table string) {
	t.Helper()

	rows, err := db.Select[struct {
		N int `db:"n"`
	}](w.firm.Client.Context(), "SELECT count(*) AS n FROM "+table+" WHERE firm_id = ?", w.firm.Model.ID)
	if err != nil || rows[0].N != 0 {
		t.Fatalf("%s holds %v rows, err %v", table, rows, err)
	}
}
