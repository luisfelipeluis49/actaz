package feature_test

import (
	"slices"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	calendarPath = "/erp/juridico/calendario"
	reviewsPath  = "/erp/juridico/prazos/revisoes/"
)

func ymd(year int, month int, day int) date.Date {
	return date.Date{Year: year, Month: time.Month(month), Day: day}
}

// calendarWorld is a firm with a case numbered at the TJSP and the seeded TJSP court.
type calendarWorld struct {
	firm  *tests.Firm
	admin *tests.Member
	court models.Court
	kase  models.LegalCase
}

func newCalendarWorld(t *testing.T) calendarWorld {
	t.Helper()

	firm := tests.NewFirm(t)
	number := "0001234-56.2026.8.26.0100"

	return calendarWorld{
		firm: firm, admin: firm.Admin(), court: seededCourt(t, firm, 8, 26),
		kase: firm.Case(func(c *models.LegalCase) { c.CaseNumber = &number; c.Title = "Ação de Cobrança A" }),
	}
}

func seededCourt(t testing.TB, firm *tests.Firm, segment, tribunal int) models.Court {
	t.Helper()

	court, err := model.Query[models.Court]().WhereEq("segment", segment).WhereEq("tribunal_code", tribunal).First(firm.Client.Context())
	if err != nil {
		t.Fatalf("seeded court %d.%02d: %v", segment, tribunal, err)
	}

	return court
}

// holidayBody is a firm closure on Tue 15/09/2026 at the TJSP, as the form sends it.
func holidayBody(courtID int64) map[string]any {
	return map[string]any{
		"scope": "tribunal", "segment": nil, "court_id": courtID, "court_unit_id": nil, "applies_to": "all",
		"entry_type": "no_court_business", "starts_on": "2026-09-15", "ends_on": "2026-09-15", "starts_time": nil,
		"ends_time": nil, "title": "Fechamento do fórum por obras", "legal_basis": "Comunicado de teste nº 1/2026",
		"source_url": "https://www.tjsp.jus.br/Comunicado/1", "change_reason": nil,
	}
}

// proceduralDeadline stores the deadline of the rust tests: availability Fri 04/09/2026, 15 business days, TJSP
// (8.26): publication Tue 08/09 and fatal Tue 29/09/2026; with a closure on Tue 15/09 (Art. 216 CPC) it is Wed 30/09.
func (w calendarWorld) proceduralDeadline(t testing.TB) models.Deadline {
	t.Helper()

	ref, _ := courtref.Parse("8.26")

	return w.deadlineWith(t, ymd(2026, 9, 4), 15, ref)
}

func (w calendarWorld) deadline(t testing.TB, id int64) models.Deadline {
	t.Helper()

	row, err := model.Query[models.Deadline]().WhereEq("id", id).First(w.firm.Client.Context())
	if err != nil {
		t.Fatalf("deadline %d: %v", id, err)
	}

	return row
}

func (w calendarWorld) firmEntry(t testing.TB) models.CalendarEntry {
	t.Helper()

	row, err := model.Query[models.CalendarEntry]().WhereEq("firm_id", w.firm.Model.ID).WhereEq("is_current", true).First(w.firm.Client.Context())
	if err != nil {
		t.Fatalf("firm entry: %v", err)
	}

	return row
}

func (w calendarWorld) pendingReview(t testing.TB, deadlineID int64) models.DeadlineReview {
	t.Helper()

	row, err := model.Query[models.DeadlineReview]().WhereEq("deadline_id", deadlineID).WhereEq("status", models.ReviewPending).First(w.firm.Client.Context())
	if err != nil {
		t.Fatalf("pending review of deadline %d: %v", deadlineID, err)
	}

	return row
}

func seededEntry(t testing.TB, firm *tests.Firm, key string) models.CalendarEntry {
	t.Helper()

	row, err := model.Query[models.CalendarEntry]().WhereEq("import_source", "seed").WhereEq("import_external_id", key).First(firm.Client.Context())
	if err != nil {
		t.Fatalf("seeded entry %q: %v", key, err)
	}

	return row
}

func wantDate(t testing.TB, what string, got date.Date, want string) {
	t.Helper()

	if got.String() != want {
		t.Fatalf("%s = %s, want %s", what, got, want)
	}
}

// wantLog checks that the firm logged the action for the subject.
func wantLog(t testing.TB, w calendarWorld, action string, subjectID int64) {
	t.Helper()

	n, err := model.Query[models.ActivityLog]().WhereEq("firm_id", w.firm.Model.ID).WhereEq("action", action).WhereEq("subject_id", subjectID).Count(w.firm.Client.Context())
	if err != nil || n == 0 {
		t.Fatalf("no %q log for subject %d: %v", action, subjectID, err)
	}
}

// deadlineWith stores a procedural availability deadline of the given length at the court.
func (w calendarWorld) deadlineWith(t testing.TB, trigger date.Date, length int, court courtref.Ref) models.Deadline {
	t.Helper()

	row, err := deadlinecalc.Create(w.firm.Client.Context(), &w.kase, &w.admin.User.ID, deadlinecalc.New{
		Title: "Prazo", Request: deadlines.Request{
			Kind: deadlines.Procedural, TriggerKind: deadlines.Availability, TriggerDate: trigger, Length: length,
			Unit: deadlines.BusinessDays, Court: court, SoftOffsetDays: 2,
		},
	})
	if err != nil {
		t.Fatalf("creating the deadline: %v", err)
	}

	return row
}

// wantDeadlineTitles checks the titles of the deadlines on an index page.
func wantDeadlineTitles(t testing.TB, res *webtest.Response, want ...string) {
	t.Helper()

	rows := res.Prop[[]map[string]any]("deadlines")
	got := make([]string, 0, len(rows))
	for _, row := range rows {
		got = append(got, row["title"].(string))
	}
	if len(got) != len(want) || (len(got) > 0 && !slices.Equal(got, want)) {
		t.Fatalf("deadlines = %q, want %q", got, want)
	}
}
