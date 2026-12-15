package feature_test

import (
	"encoding/json"
	"fmt"
	"net/url"
	"slices"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/tests"
)

type round2Preview struct {
	Error       string `json:"error"`
	Calculation struct {
		FatalDate string `json:"fatal_date"`
		Warnings  []struct {
			Code string `json:"code"`
		} `json:"warnings"`
	} `json:"calculation"`
}

func previewQuery(t *testing.T, w calendarWorld, query string) round2Preview {
	t.Helper()
	url := fmt.Sprintf("/erp/juridico/prazos/calculo?legal_case_id=%d&kind=procedural&unit=business_days&soft_offset_days=0&%s", w.kase.ID, query)
	res := tests.JSON(w.admin.Client()).Get(url).AssertOK()
	var out round2Preview
	if err := json.Unmarshal([]byte(res.Body), &out); err != nil {
		t.Fatal(err)
	}

	return out
}

func round2Codes(p round2Preview) []string {
	codes := make([]string, 0, len(p.Calculation.Warnings))
	for _, w := range p.Calculation.Warnings {
		codes = append(codes, w.Code)
	}

	return codes
}

func assertRound2Fatal(t *testing.T, w calendarWorld, query, want string) round2Preview {
	t.Helper()
	p := previewQuery(t, w, query)
	if p.Calculation.FatalDate != want {
		t.Fatalf("preview(%s) = %s, want %s", query, p.Calculation.FatalDate, want)
	}

	return p
}

func TestADeadlineWithAPortalIntimationKeepsTheEarlierDate(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	body := map[string]any{
		"legal_case_id": w.kase.ID, "title": "Contestação", "kind": "procedural",
		"trigger_kind": "availability", "trigger_date": "2027-03-08",
		"alternate_trigger_kind": "tacit_electronic", "alternate_trigger_date": "2027-03-08",
		"length": 15, "unit": "business_days", "soft_offset_days": 0,
	}
	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(deadlinesPath, body))
	assertAdoptedPrimaryChannel(t, w)
	bad := override(body, map[string]any{"title": "Réplica", "trigger_kind": "intimation"})
	tests.AssertValidation422(t, tests.JSON(w.admin.Client()).PostJSON(deadlinesPath, bad), "alternate_trigger_kind")
}

func assertAdoptedPrimaryChannel(t *testing.T, w calendarWorld) {
	t.Helper()
	dl, err := model.Query[models.Deadline]().WhereEq("legal_case_id", w.kase.ID).First(w.firm.Client.Context())
	if err != nil || dl.FatalDeadline != ymd(2027, 4, 1) {
		t.Fatalf("deadline = %+v (err=%v), want fatal 2027-04-01", dl, err)
	}
	if dl.TriggerKind == nil || *dl.TriggerKind != deadlines.Availability || dl.AlternateTriggerKind == nil || *dl.AlternateTriggerKind != deadlines.TacitElectronic || dl.AlternateTriggerDate == nil || *dl.AlternateTriggerDate != ymd(2027, 3, 8) {
		t.Fatalf("triggers = (%v, %v, %v)", dl.TriggerKind, dl.AlternateTriggerKind, dl.AlternateTriggerDate)
	}
	channels := dl.Calculation.V.Channels
	if channels == nil || channels.Adopted != deadlines.ChannelPrimary || channels.AlternateFatalDate != ymd(2027, 4, 12) {
		t.Fatalf("channels = %+v", channels)
	}
}

func TestSTFSeedsSuspendDeadlinesInJulyAndJanuary(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)

	july := assertRound2Fatal(t, w, "court_ref=1.00&trigger_kind=publication&trigger_date=2027-06-29&length=5", "2027-08-04")
	codes := round2Codes(july)
	if !slices.Contains(codes, "stf_collective_vacation") || !slices.Contains(codes, "stf_dj_do_dia") {
		t.Fatalf("STF July 2027 codes = %v", codes)
	}
	assertRound2Fatal(t, w, "court_ref=1.00&trigger_kind=publication&trigger_date=2026-06-30&length=5", "2026-08-06")
	assertRound2Fatal(t, w, "court_ref=1.00&trigger_kind=publication&trigger_date=2026-12-18&length=5", "2027-02-05")
	assertRound2Fatal(t, w, "court_ref=1.00&trigger_kind=publication&trigger_date=2026-03-31&length=3", "2026-04-08")
	assertRound2Fatal(t, w, "court_ref=1.00&trigger_kind=publication&trigger_date=2027-03-23&length=3", "2027-03-31")
}

func TestSTFPortalTriggersNeedThePersonalIntimationPrerogative(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)
	base := "court_ref=1.00&trigger_kind=intimation&trigger_date=2027-03-09&length=5"

	if refused := previewQuery(t, w, base); !strings.Contains(refused.Error, "Res. STF 700/2020") {
		t.Fatalf("expected Res. STF 700/2020 error, got %+v", refused)
	}
	allowed := assertRound2Fatal(t, w, base+"&personal_intimation=1", "2027-03-16")
	if !slices.Contains(round2Codes(allowed), "stf_personal_intimation") {
		t.Fatalf("allowed codes = %v", round2Codes(allowed))
	}
}

func TestSTJSeedsAddCorpusChristiAndTheFerias(t *testing.T) {
	t.Parallel()
	w := newCalendarWorld(t)

	corpus := assertRound2Fatal(t, w, "court_ref=3.00&trigger_kind=publication&trigger_date=2027-05-25&length=3", "2027-05-31")
	for _, c := range round2Codes(corpus) {
		if strings.HasPrefix(c, "court_calendar") {
			t.Fatalf("unexpected court_calendar warning: %v", round2Codes(corpus))
		}
	}
	july := assertRound2Fatal(t, w, "court_ref=3.00&trigger_kind=publication&trigger_date=2026-06-30&length=5", "2026-08-06")
	if !slices.Contains(round2Codes(july), "stj_collective_vacation") {
		t.Fatalf("STJ July 2026 codes = %v", round2Codes(july))
	}
}

func TestAFilingInCampoGrandeIsReadInCampoGrandeTime(t *testing.T) {
	t.Parallel()
	firm := tests.NewFirm(t, withVaultDisks())
	admin := firm.Admin()
	kase := firm.Case()
	ms, err := model.Query[models.CourtUnit]().WhereEq("external_code", "trf3-turma-ms").First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	d := createCampoGrandeDeadline(t, firm, kase.ID, admin.User.ID, ms.ID)
	form := url.Values{"protocol_number": {"PJE-2026-000777"}, "filed_at": {"2026-06-16T00:30"}}
	file := webtest.File{Field: "proof", Name: "recibo.pdf", Content: samplePDF}
	res := admin.Client().WithoutRedirects().Upload(fmt.Sprintf("/erp/juridico/prazos/%d/protocolo", d.ID), form, file).AssertFound()
	res.AssertSessionMissing("warning")
	assertCampoGrandeFilingLog(t, firm, d.ID)
}

func createCampoGrandeDeadline(t *testing.T, firm *tests.Firm, caseID, assigneeID, msID int64) models.Deadline {
	t.Helper()
	ref := fmt.Sprintf("4.03/%d", msID)
	return firm.Deadline(caseID, func(d *models.Deadline) {
		st := models.WorkflowInProgress
		d.AssigneeID = &assigneeID
		d.WorkflowStatus = &st
		d.SoftDeadline = date.Date{Year: 2026, Month: time.June, Day: 12}
		d.FatalDeadline = date.Date{Year: 2026, Month: time.June, Day: 15}
		d.CourtRef = &ref
	})
}

func assertCampoGrandeFilingLog(t *testing.T, firm *tests.Firm, deadlineID int64) {
	t.Helper()
	log, err := model.Query[models.ActivityLog]().WhereEq("action", "deadline.filed").WhereEq("subject_id", deadlineID).First(firm.Client.Context())
	if err != nil {
		t.Fatal(err)
	}
	if log.Metadata.V["after_fatal_deadline"] != false || log.Metadata.V["time_zone"] != "America/Campo_Grande" {
		t.Fatalf("unexpected metadata: %v", log.Metadata.V)
	}
}
