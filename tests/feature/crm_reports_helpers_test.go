package feature_test

import (
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const crmReportsPath = "/erp/crm/relatorios"

type reportOppSpec struct {
	status, area, created, decided, source string
	responsible                            *int64
	reason                                 *string
}

type retainedSpec struct {
	month, area, outcome string
	source, reason       *string
	assignee             *int64
	count                int64
}

func insertReportOpp(t *testing.T, client *laraveltest.Client, firmID int64, s reportOppSpec) int64 {
	t.Helper()
	contact := models.Contact{FirmID: firmID, Name: "Pessoa de Teste", Source: models.ContactSource(s.source)}
	if err := model.Create(client.Context(), &contact); err != nil {
		t.Fatal(err)
	}
	_, _ = db.Exec(client.Context(), "UPDATE contacts SET created_at = ?::timestamptz WHERE firm_id = ? AND id = ?", s.created, firmID, contact.ID)
	oppID, err := db.SelectOne[int64](client.Context(), reportOppSQL,
		firmID, contact.ID, s.area, s.responsible, s.created, s.decided, s.decided, s.reason, firmID, s.status)
	if err != nil {
		t.Fatal(err)
	}
	return oppID
}

const reportOppSQL = `INSERT INTO opportunities (firm_id, contact_id, title, stage_id, practice_area, status,
		                            responsible_member_id, created_at, won_at, lost_at, loss_reason)
	SELECT ?, ?, 'Atendimento de teste', id, ?, kind, ?, ?::timestamptz,
	       CASE WHEN kind = 'won' THEN ?::timestamptz END,
	       CASE WHEN kind = 'lost' THEN ?::timestamptz END,
	       CASE WHEN kind = 'lost' THEN ? END
	FROM funnel_stages WHERE firm_id = ? AND kind = ? ORDER BY position LIMIT 1 RETURNING id`

func insertRetainedAgg(t *testing.T, client *laraveltest.Client, firmID int64, r retainedSpec) {
	t.Helper()
	if _, err := db.Exec(client.Context(),
		`INSERT INTO crm_funnel_aggregates (firm_id, period_month, practice_area, source_channel, outcome, loss_reason, assignee_membership_id, count)
		 VALUES (?, ?::date, ?, ?, ?, ?, ?, ?)`,
		firmID, r.month, r.area, r.source, r.outcome, r.reason, r.assignee, r.count); err != nil {
		t.Fatal(err)
	}
}

func createReportFirm(t *testing.T, client *laraveltest.Client, slug string) int64 {
	t.Helper()
	f := models.Firm{Name: slug, Slug: slug}
	if err := model.Create(client.Context(), &f); err != nil {
		t.Fatal(err)
	}
	for i, stage := range []struct{ name, kind string }{{"Novo", "open"}, {"Ganho", "won"}, {"Perdido", "lost"}} {
		_, _ = db.Exec(client.Context(), "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES (?, ?, ?, ?)", f.ID, stage.name, i+1, stage.kind)
	}
	return f.ID
}

func visitReport(client *laraveltest.Client, user models.User, query string) *webtest.Response {
	return tests.Visit(client.ActingAs(&user)).Get(crmReportsPath + query)
}

func collectNumbersAndKeys(v any, numbers *[]int64, keys *[]string) {
	switch node := v.(type) {
	case float64:
		*numbers = append(*numbers, int64(node))
	case []any:
		for _, item := range node {
			collectNumbersAndKeys(item, numbers, keys)
		}
	case map[string]any:
		for k, item := range node {
			*keys = append(*keys, k)
			collectNumbersAndKeys(item, numbers, keys)
		}
	}
}
