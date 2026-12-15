package feature_test

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestReportsAreAdminOnly(t *testing.T) {
	env := seedFunnelEnv(t)
	env.client.WithoutRedirects().Get(crmReportsPath).AssertRedirect("/login")
	tests.AssertInertia(t, visitReport(env.client, env.admin, ""), "Erp/Crm/Reports", nil)
	for _, login := range []string{"autonomo", "supervisionado", "colaborador"} {
		u := userByEmail(t, env.client, login+"@gammarogoncalves.com.br")
		env.client.ActingAs(&u).Get(crmReportsPath).AssertForbidden()
	}
}

func TestLiveAndRetainedRowsSumPerDimension(t *testing.T) {
	env := seedFunnelEnv(t)
	adminMember := fuMemberID(t, env.client, env.admin, env.firm.ID)
	preco, wa := "preco", "whatsapp"
	for _, status := range []string{"won", "won", "open"} {
		insertReportOpp(t, env.client, env.firm.ID, reportOppSpec{
			status: status, area: "civel", created: "2027-03-10 12:00+00",
			decided: "2027-03-12 12:00+00", responsible: &adminMember, source: wa,
		})
	}
	insertRetainedAgg(t, env.client, env.firm.ID, retainedSpec{month: "2027-03-01", area: "civel", source: &wa, outcome: "won", assignee: &adminMember, count: 3})
	insertRetainedAgg(t, env.client, env.firm.ID, retainedSpec{month: "2027-03-01", area: "civel", source: &wa, outcome: "lost", reason: &preco, assignee: &adminMember, count: 1})
	visitReport(env.client, env.admin, "?de=2027-03&ate=2027-03").
		AssertProp("report.totals", map[string]any{"created": 7, "won": 5, "lost": 1, "open": 1, "conversion_bp": 8333}).
		AssertProp("report.by_lawyer", []any{map[string]any{"kind": "member", "name": env.admin.Name, "won": 5, "lost": 1, "conversion_bp": 8333}}).
		AssertProp("report.by_area", []any{map[string]any{"area": "civel", "created": 7, "won": 5, "lost": 1, "conversion_bp": 8333}}).
		AssertProp("report.by_loss_reason", []any{map[string]any{"loss_reason": "preco", "count": 1}}).
		AssertProp("report.by_channel", []any{map[string]any{"channel": "whatsapp", "created": 7, "won": 5, "lost": 1, "conversion_bp": 8333}})
}

func TestCohortIsTheCreationMonth(t *testing.T) {
	env := seedFunnelEnv(t)
	insertReportOpp(t, env.client, env.firm.ID, reportOppSpec{
		status: "won", area: "civel", created: "2027-01-10 12:00+00", decided: "2027-03-05 12:00+00", source: "manual",
	})
	visitReport(env.client, env.admin, "?de=2027-01&ate=2027-03").AssertProp("report.by_month", []any{
		map[string]any{"month": "2027-01", "created": 1, "won": 1, "lost": 0},
		map[string]any{"month": "2027-02", "created": 0, "won": 0, "lost": 0},
		map[string]any{"month": "2027-03", "created": 0, "won": 0, "lost": 0},
	})
}

func TestFiltersNarrowAndMonthBoundsAreInclusive(t *testing.T) {
	env := seedFunnelEnv(t)
	for _, created := range []string{"2027-02-28 12:00+00", "2027-03-01 02:30+00"} {
		insertReportOpp(t, env.client, env.firm.ID, reportOppSpec{status: "won", area: "civel", created: created, decided: created, source: "website_form"})
	}
	conc := "concorrencia"
	insertReportOpp(t, env.client, env.firm.ID, reportOppSpec{status: "lost", area: "trabalhista", created: "2027-04-01 12:00+00", decided: "2027-04-02 12:00+00", reason: &conc, source: "whatsapp"})
	visitReport(env.client, env.admin, "?de=2027-02&ate=2027-03").AssertProp("report.totals.created", 2).AssertProp("report.by_month.0.created", 2)
	visitReport(env.client, env.admin, "?de=2027-03&ate=2027-03").AssertProp("report.totals.created", 0)
	visitReport(env.client, env.admin, "?de=2027-02&ate=2027-04&area=trabalhista").
		AssertProp("report.totals", map[string]any{"created": 1, "won": 0, "lost": 1, "open": 0, "conversion_bp": 0}).
		AssertProp("report.by_loss_reason", []any{map[string]any{"loss_reason": "concorrencia", "count": 1}})
	visitReport(env.client, env.admin, "?de=2027-02&ate=2027-04&canal=whatsapp").AssertProp("report.totals.created", 1)
}

func TestInvalidFiltersAnswer422(t *testing.T) {
	env := seedFunnelEnv(t)
	cases := []struct{ query, field string }{
		{"de=2027-13&ate=2027-12", "de"},
		{"de=2027-3&ate=2027-12", "de"},
		{"de=2027-+1&ate=2027-12", "de"},
		{"de=2027-01&ate=2027-+1", "ate"},
		{"de=2027-03&ate=2027-02", "ate"},
		{"de=2026-01&ate=2029-01", "de"},
		{"de=2027-01&ate=2027-01&area=bogus", "area"},
		{"de=2027-01&ate=2027-01&canal=fax", "canal"},
	}
	for _, tc := range cases {
		res := tests.JSON(env.client.ActingAs(&env.admin)).Get(crmReportsPath + "?" + tc.query)
		tests.AssertValidation422(t, res, tc.field)
	}
}

func TestThirtySixMonthsIsTheLongestRange(t *testing.T) {
	env := seedFunnelEnv(t)
	res := visitReport(env.client, env.admin, "?de=2025-01&ate=2027-12")
	assertPropLen(t, res, "report.by_month", 36)
}

func TestLawyerRowsCoverUnassignedAndRemovedMembers(t *testing.T) {
	env := seedFunnelEnv(t)
	semRetorno := "sem_retorno"
	insertReportOpp(t, env.client, env.firm.ID, reportOppSpec{
		status: "lost", area: "civel", created: "2027-05-10 12:00+00",
		decided: "2027-05-11 12:00+00", reason: &semRetorno, source: "manual",
	})
	manual := "manual"
	removedID := int64(999_999_999)
	insertRetainedAgg(t, env.client, env.firm.ID, retainedSpec{
		month: "2027-05-01", area: "civel", source: &manual, outcome: "won", assignee: &removedID, count: 1,
	})
	visitReport(env.client, env.admin, "?de=2027-05&ate=2027-05").AssertProp("report.by_lawyer", []any{
		map[string]any{"kind": "removed", "name": nil, "won": 1, "lost": 0, "conversion_bp": 10000},
		map[string]any{"kind": "unassigned", "name": nil, "won": 0, "lost": 1, "conversion_bp": 0},
	})
}

func TestOtherFirmsAreNeverCounted(t *testing.T) {
	env := seedFunnelEnv(t)
	other := createReportFirm(t, env.client, "outro-relatorio")
	insertReportOpp(t, env.client, env.firm.ID, reportOppSpec{status: "won", area: "civel", created: "2027-06-10 12:00+00", decided: "2027-06-11 12:00+00", source: "manual"})
	for range 2 {
		insertReportOpp(t, env.client, other, reportOppSpec{status: "won", area: "civel", created: "2027-06-10 12:00+00", decided: "2027-06-11 12:00+00", source: "manual"})
	}
	manual := "manual"
	insertRetainedAgg(t, env.client, other, retainedSpec{month: "2027-06-01", area: "civel", source: &manual, outcome: "won", count: 3})
	visitReport(env.client, env.admin, "?de=2027-06&ate=2027-06").AssertProp("report.totals", map[string]any{"created": 1, "won": 1, "lost": 0, "open": 0, "conversion_bp": 10000})
}

func TestContactDataNeverReachesThePage(t *testing.T) {
	env := seedFunnelEnv(t)
	email, phone := "zeferino.quimbundo@example.test", "+55 11 90000-1234"
	secret := models.Contact{FirmID: env.firm.ID, Name: "Zeferino Quimbundo", Email: &email, Phone: &phone}
	_ = model.Create(env.client.Context(), &secret)
	enc, _ := crypt.From(env.client.Context())
	encSubj := enc.EncryptString("Assunto Confidencial Distintivo")
	encDesc := enc.EncryptString("Descricao Sigilosa Distintiva")
	_, _ = db.Exec(env.client.Context(), "UPDATE contacts SET created_at = '2027-07-01 12:00+00', subject = ?, description = ? WHERE firm_id = ? AND id = ?", encSubj, encDesc, env.firm.ID, secret.ID)
	_, _ = db.Exec(env.client.Context(),
		`INSERT INTO opportunities (firm_id, contact_id, title, stage_id, practice_area, status, created_at, lost_at, loss_reason)
		 SELECT ?, ?, 'Caso Quimbundo Confidencial', id, 'civel', 'lost', '2027-07-01 12:00+00', '2027-07-02 12:00+00', 'preco'
		 FROM funnel_stages WHERE firm_id = ? AND kind = 'lost' ORDER BY position LIMIT 1`, env.firm.ID, secret.ID, env.firm.ID)
	res := visitReport(env.client, env.admin, "?de=2027-07&ate=2027-07").AssertOK()
	assertNoLeakedNeedles(t, res.Body, "Zeferino", "Quimbundo", "zeferino", "example.test", "90000-1234", "Confidencial", "Distintivo", "Sigilosa")
	assertNoContactKeysOrID(t, res, secret.ID)
}

func assertNoLeakedNeedles(t *testing.T, body string, needles ...string) {
	t.Helper()
	for _, needle := range needles {
		if strings.Contains(body, needle) {
			t.Fatalf("report leaked %q", needle)
		}
	}
}

func assertNoContactKeysOrID(t *testing.T, res *webtest.Response, contactID int64) {
	t.Helper()
	var numbers []int64
	var keys []string
	collectNumbersAndKeys(inertiaPropAt(t, res, "report"), &numbers, &keys)
	collectNumbersAndKeys(inertiaPropAt(t, res, "filters"), &numbers, &keys)
	if slices.Contains(numbers, contactID) {
		t.Fatalf("contact id %d is in report props", contactID)
	}
	for _, forbidden := range []string{"id", "contact_id", "contact", "email", "phone", "subject", "description", "title", "membership_id"} {
		if slices.Contains(keys, forbidden) {
			t.Fatalf("report props expose key %q", forbidden)
		}
	}
}

func TestDefaultsToTheLastTwelveMonths(t *testing.T) {
	env := seedFunnelEnv(t)
	env.client.TravelTo(fuInstant(t, "2027-04-15T12:00:00Z"))
	res := visitReport(env.client, env.admin, "").
		AssertProp("filters.de", "2026-05").AssertProp("filters.ate", "2027-04")
	assertPropLen(t, res, "report.by_month", 12)
	res.AssertProp("report.by_month.0.month", "2026-05").AssertProp("report.by_month.11.month", "2027-04")
}

func TestForeignMembershipIDsShowAsOneRemovedRow(t *testing.T) {
	env := seedFunnelEnv(t)
	other := createReportFirm(t, env.client, "outro-membro-relatorio")
	profileID, _ := db.SelectOne[int64](env.client.Context(), "SELECT profile_id FROM firm_user WHERE firm_id = ? AND user_id = ?", env.firm.ID, env.admin.ID)
	outsider := models.User{Name: "Advogada Externa Distintiva", Email: "externa.distintiva@outro.com.br"}
	_ = model.Create(env.client.Context(), &outsider)
	fu := models.FirmUser{FirmID: other, UserID: outsider.ID, ProfileID: profileID, Active: true}
	_ = model.Create(env.client.Context(), &fu)
	manual := "manual"
	missingID := int64(999_999_999)
	insertRetainedAgg(t, env.client, env.firm.ID, retainedSpec{month: "2027-08-01", area: "civel", source: &manual, outcome: "won", assignee: &fu.ID, count: 2})
	insertRetainedAgg(t, env.client, env.firm.ID, retainedSpec{month: "2027-08-01", area: "civel", source: &manual, outcome: "won", assignee: &missingID, count: 1})
	res := visitReport(env.client, env.admin, "?de=2027-08&ate=2027-08").
		AssertProp("report.by_lawyer", []any{map[string]any{"kind": "removed", "name": nil, "won": 3, "lost": 0, "conversion_bp": 10000}})
	if strings.Contains(res.Body, "Advogada Externa") || strings.Contains(res.Body, "externa.distintiva") {
		t.Fatalf("foreign member leaked into report: %s", res.Body)
	}
}

func TestRetentionErasureIsCountedOnce(t *testing.T) {
	env := seedFunnelEnv(t)
	adminMember := fuMemberID(t, env.client, env.admin, env.firm.ID)
	spec := func(status string) reportOppSpec {
		return reportOppSpec{status: status, area: "civel", created: "2027-03-15 12:00+00", decided: "2027-03-15 12:00+00", responsible: &adminMember, source: "manual"}
	}
	insertReportOpp(t, env.client, env.firm.ID, spec("won"))
	requested := insertReportOpp(t, env.client, env.firm.ID, spec("open"))
	swept := insertReportOpp(t, env.client, env.firm.ID, spec("open"))
	path := fmt.Sprintf("%s?de=2027-03&ate=2027-03", "")
	visitReport(env.client, env.admin, path).AssertProp("report.totals", map[string]any{"created": 3, "won": 1, "lost": 0, "open": 2, "conversion_bp": 10000})
	// Simulate retention erasure + sweep replacing live rows with crm_funnel_aggregates (crm_retention slice not yet ported).
	simulateRetentionErasure(t, env, requested, adminMember, "outro")
	visitReport(env.client, env.admin, path).AssertProp("report.totals", map[string]any{"created": 3, "won": 1, "lost": 1, "open": 1, "conversion_bp": 5000})
	simulateRetentionErasure(t, env, swept, adminMember, "sem_retorno")
	visitReport(env.client, env.admin, path).
		AssertProp("report.totals", map[string]any{"created": 3, "won": 1, "lost": 2, "open": 0, "conversion_bp": 3333}).
		AssertProp("report.by_loss_reason", []any{map[string]any{"loss_reason": "sem_retorno", "count": 1}, map[string]any{"loss_reason": "outro", "count": 1}})
}

func simulateRetentionErasure(t *testing.T, env funnelEnv, oppID, adminMember int64, reason string) {
	t.Helper()
	manual := "manual"
	_, _ = db.Exec(env.client.Context(), "DELETE FROM follow_ups WHERE firm_id = ? AND opportunity_id = ?", env.firm.ID, oppID)
	_, _ = db.Exec(env.client.Context(), "DELETE FROM opportunities WHERE firm_id = ? AND id = ?", env.firm.ID, oppID)
	insertRetainedAgg(t, env.client, env.firm.ID, retainedSpec{month: "2027-03-01", area: "civel", source: &manual, outcome: "lost", reason: &reason, assignee: &adminMember, count: 1})
}
