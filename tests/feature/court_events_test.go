package feature_test

import (
	"fmt"
	"testing"
	"time"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestHearingsAreCreatedInUtcUpdatedAndDeletedWithActivity(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := w.admin.Client().WithoutRedirects()
	body := override(hearingBody(w.kase.ID), map[string]any{"responsible_user_id": w.firm.Staff().User.ID})
	wantSaved(t, client.PostJSON(hearingsPath, body))

	hearing := onlyHearing(t, w.firm, w.kase.ID)
	// 23:30 in São Paulo (UTC-3) is 02:30 UTC of the next day.
	wantHearingStored(t, w, hearing)
	held := override(body, map[string]any{"status": "held", "outcome_notes": "Acordo não obtido; designada instrução."})
	wantSaved(t, client.PutJSON(fmt.Sprintf("%s/%d", hearingsPath, hearing.ID), held))
	wantHearingEdited(t, w, hearing.ID)
	wantSaved(t, client.DeleteJSON(fmt.Sprintf("%s/%d", hearingsPath, hearing.ID)))
	wantActions(t, actionsFor(t, w.firm, "Hearing", hearing.ID), "hearing.created", "hearing.updated", "hearing.status_changed", "hearing.deleted")
}

func wantHearingStored(t testing.TB, w calendarWorld, hearing models.Hearing) {
	t.Helper()

	if !hearing.StartsAt.Equal(time.Date(2026, 12, 11, 2, 30, 0, 0, time.UTC)) || hearing.Status != "scheduled" || *hearing.CreatedByID != w.admin.User.ID {
		t.Fatalf("stored %+v", hearing)
	}
	if !hearing.EndsAt.Equal(time.Date(2026, 12, 11, 3, 30, 0, 0, time.UTC)) {
		t.Fatalf("ends_at = %v", hearing.EndsAt)
	}
}

// wantHearingEdited checks the update log keeps field names, never values.
func wantHearingEdited(t testing.TB, w calendarWorld, id int64) {
	t.Helper()

	logs := courtLogs(t, w.firm, "Hearing", id)
	if got := fmt.Sprint(logs["hearing.updated"]["fields"]); got != "[status outcome_notes]" {
		t.Fatalf("updated fields = %s", got)
	}
	change := logs["hearing.status_changed"]
	if change["from"] != "scheduled" || change["to"] != "held" || change["legal_case_id"] != float64(w.kase.ID) {
		t.Fatalf("status change = %v", change)
	}
}

func TestHearingValidationMessagesAreInPortuguese(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := tests.JSON(w.admin.Client())
	empty := map[string]any{"legal_case_id": w.kase.ID}
	for field, message := range map[string]string{
		"hearing_type": "Selecione o tipo de audiência.", "starts_at": "Informe a data e a hora de início.",
		"mode": "Selecione a modalidade.", "status": "Selecione a situação.",
	} {
		client.PostJSON(hearingsPath, empty).AssertInvalidMessage(field, message)
	}
	base := hearingBody(w.kase.ID)
	client.PostJSON(hearingsPath, override(base, map[string]any{"link": nil})).AssertInvalidMessage("link", "Informe o link da audiência virtual.")
	client.PostJSON(hearingsPath, override(base, map[string]any{"mode": "in_person"})).AssertInvalidMessage("location", "Informe o local da audiência presencial.")
	client.PostJSON(hearingsPath, override(base, map[string]any{"link": "não é um link"})).AssertInvalidMessage("link", "Informe um link válido, começando com http:// ou https://.")
	client.PostJSON(hearingsPath, override(base, map[string]any{"ends_at": "2026-12-10T22:00"})).AssertInvalidMessage("ends_at", "O término deve ser depois do início.")
	wantNone(t, w, "hearings")
}

func TestExpertExaminationsStoreFeesInCentsAndLogStatusChanges(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := w.admin.Client().WithoutRedirects()
	wantSaved(t, client.PostJSON(examinationsPath, examinationBody(w.kase.ID)))

	exam := onlyExamination(t, w.firm, w.kase.ID)
	wantExaminationStored(t, w, exam.ID)
	filed := override(examinationBody(w.kase.ID), map[string]any{"status": "report_filed"})
	wantSaved(t, client.PutJSON(fmt.Sprintf("%s/%d", examinationsPath, exam.ID), filed))
	if got := onlyExamination(t, w.firm, w.kase.ID).Status; got != "report_filed" {
		t.Fatalf("status = %s", got)
	}
	wantSaved(t, client.DeleteJSON(fmt.Sprintf("%s/%d", examinationsPath, exam.ID)))
	wantActions(t, actionsFor(t, w.firm, "ExpertExamination", exam.ID),
		"expert_examination.created", "expert_examination.updated", "expert_examination.status_changed", "expert_examination.deleted")
}

func wantExaminationStored(t testing.TB, w calendarWorld, id int64) {
	t.Helper()

	got := onlyExamination(t, w.firm, w.kase.ID)
	if got.ID != id || got.FirmID != w.firm.Model.ID || *got.FeeCents != 123456 || got.Currency != "BRL" {
		t.Fatalf("stored %+v", got)
	}
	wantDate(t, "appointment order", *got.AppointmentOrderDate, "2026-12-01")
	wantDate(t, "report due", *got.ReportDueOn, "2027-02-10")
	if !got.ExaminationAt.Equal(time.Date(2026, 12, 15, 17, 0, 0, 0, time.UTC)) {
		t.Fatalf("examination_at = %v", got.ExaminationAt)
	}
}

func TestExpertExaminationValidationMessagesAreInPortuguese(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	bad := map[string]any{"legal_case_id": w.kase.ID, "fee": "1234.56", "status": "unknown", "examination_at": "15/12/2026"}
	res := tests.JSON(w.admin.Client()).PostJSON(examinationsPath, bad)
	res.AssertInvalidMessage("expert_name", "Informe o nome do perito.")
	res.AssertInvalidMessage("fee", "Informe o valor em reais, por exemplo 1.234,56.")
	res.AssertInvalidMessage("status", "Selecione uma situação válida.")
	res.AssertInvalidMessage("examination_at", "Informe data e hora válidas.")
	wantNone(t, w, "expert_examinations")
}

func TestTheDialogJsonPayloadsWithBlankOptionalsAreAccepted(t *testing.T) {
	t.Parallel()

	w := newCalendarWorld(t)
	client := w.admin.Client().WithoutRedirects()
	blank := map[string]any{
		"legal_case_id": fmt.Sprint(w.kase.ID), "expert_name": "Perito sem datas", "specialty": "", "appointment_order_date": "",
		"examination_at": "", "examination_place": "", "report_due_on": "", "assistant_expert_name": "", "fee": "",
		"status": "appointed", "responsible_user_id": "", "notes": "",
	}
	wantSaved(t, client.PostJSON(examinationsPath, blank))
	if got := onlyExamination(t, w.firm, w.kase.ID); got.FeeCents != nil || got.ExaminationAt != nil {
		t.Fatalf("blank optionals stored %+v", got)
	}
	wantBlankHearing(t, w)
}

func wantBlankHearing(t testing.TB, w calendarWorld) {
	t.Helper()

	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(hearingsPath, map[string]any{
		"legal_case_id": fmt.Sprint(w.kase.ID), "hearing_type": "instruction", "starts_at": "2026-12-20T09:00", "ends_at": "", "mode": "in_person",
		"location": "Fórum João Mendes Jr., sala 1", "link": "", "status": "scheduled", "responsible_user_id": "", "outcome_notes": "",
	}))
	if got := onlyHearing(t, w.firm, w.kase.ID); got.EndsAt != nil || got.Link != nil {
		t.Fatalf("blank optionals stored %+v", got)
	}
}
