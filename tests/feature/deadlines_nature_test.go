package feature_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

// substantiveBody is a 30-day extrajudicial notice at the TRF3 (4.03).
func substantiveBody(caseID int64, nature any) map[string]any {
	body := map[string]any{
		"legal_case_id": caseID, "title": "Notificação extrajudicial", "kind": "substantive", "trigger_kind": "manual",
		"trigger_date": "2026-07-12", "length": 30, "unit": "days", "court_ref": "4.03", "soft_offset_days": 2,
	}
	if nature != nil {
		body["substantive_nature"] = nature
	}

	return body
}

func TestSubstantiveDeadlinesStoreTheirNatureAndDefaultToJudicial(t *testing.T) {
	t.Parallel()

	// #98 item 2. 12/07/2026 + 30 days → Tue 11/08/2026, an Art. 62 IV day at the TRF3 (court only).
	// Extrajudicial: not extended (CC Art. 132 §1º) → 11/08. Judicial (and unset): extended → Wed 12/08/2026.
	w := newCalendarWorld(t)
	storeNatures(t, w)
	rows := storedDeadlines(t, w)
	wantNature(t, rows[0], "extrajudicial", "2026-08-11")
	wantNature(t, rows[1], "judicial", "2026-08-12")
	if rows[2].SubstantiveNature != nil {
		t.Fatalf("a procedural deadline stored the nature %v", *rows[2].SubstantiveNature)
	}
	wantLegacyIsJudicial(t, w)
	wantPreviewNature(t, w)
}

func storeNatures(t testing.TB, w calendarWorld) {
	t.Helper()

	client := w.admin.Client().WithoutRedirects()
	client.PostJSON(deadlinesPath, substantiveBody(w.kase.ID, "extrajudicial")).AssertFound()
	client.PostJSON(deadlinesPath, substantiveBody(w.kase.ID, nil)).AssertFound()
	// A procedural deadline never stores a nature, even if one is sent.
	procedural := deadlineBody(w.kase.ID, w.admin.User.ID)
	procedural["substantive_nature"] = "extrajudicial"
	client.PostJSON(deadlinesPath, procedural).AssertFound()
}

func wantNature(t testing.TB, d models.Deadline, nature, fatal string) {
	t.Helper()

	if d.SubstantiveNature == nil || string(*d.SubstantiveNature) != nature {
		t.Fatalf("nature = %v, want %s", d.SubstantiveNature, nature)
	}
	wantDate(t, nature+" fatal date", d.FatalDeadline, fatal)
}

// wantLegacyIsJudicial recalculates a substantive deadline stored before #98
// (NULL nature) as judicial.
func wantLegacyIsJudicial(t testing.TB, w calendarWorld) {
	t.Helper()

	legacy := w.firm.Deadline(w.kase.ID, func(d *models.Deadline) {
		trigger, unit, length, court := deadlines.Manual, deadlines.Days, 30, "4.03"
		day := ymd(2026, 7, 12)
		d.Kind, d.TriggerKind, d.TriggerDate, d.Length, d.Unit, d.CourtRef = "substantive", &trigger, &day, &length, &unit, &court
	})
	req, ok := deadlinecalc.RequestFor(&legacy)
	if !ok || req.SubstantiveNature != "" {
		t.Fatalf("request = %+v, ok %v", req, ok)
	}
	calc, err := deadlinecalc.CalculateOrInvalid(w.firm.Client.Context(), w.firm.Model.ID, req)
	if err != nil {
		t.Fatal(err)
	}
	wantDate(t, "legacy fatal date", calc.FatalDate, "2026-08-12")
}

func wantPreviewNature(t testing.TB, w calendarWorld) {
	t.Helper()

	path := deadlinesPath + "/calculo?legal_case_id=" + itoa(w.kase.ID) +
		"&kind=substantive&trigger_kind=manual&trigger_date=2026-07-12&length=30&unit=days&court_ref=4.03&substantive_nature=extrajudicial"
	tests.JSON(w.admin.Client()).Get(path).AssertJSONPath("calculation.fatal_date", "2026-08-11")
}
