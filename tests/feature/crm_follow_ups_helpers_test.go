package feature_test

import (
	"encoding/json"
	"fmt"
	"strconv"
	"strings"
	"testing"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
)

const followUpsPage = "/erp/crm/follow-ups"

type fuRow struct {
	ID                  int64     `db:"id"`
	OpportunityID       int64     `db:"opportunity_id"`
	ContactID           int64     `db:"contact_id"`
	Sequence            int       `db:"sequence"`
	DueOn               date.Date `db:"due_on"`
	Status              string    `db:"status"`
	CancelReason        *string   `db:"cancel_reason"`
	ResponsibleMemberID *int64    `db:"responsible_member_id"`
	DoneByID            *int64    `db:"done_by_id"`
	CancelledByID       *int64    `db:"cancelled_by_id"`
}

func fuRowsOf(t *testing.T, client *laraveltest.Client, firmID, oppID int64) []fuRow {
	t.Helper()
	rows, err := db.Select[fuRow](client.Context(),
		`SELECT id, opportunity_id, contact_id, sequence, due_on, status, cancel_reason,
		        responsible_member_id, done_by_id, cancelled_by_id
		 FROM follow_ups WHERE firm_id = ? AND opportunity_id = ? ORDER BY sequence`, firmID, oppID)
	if err != nil {
		t.Fatal(err)
	}
	return rows
}

func assertFUStatuses(t *testing.T, rows []fuRow, wantStatus string, wantReason string) {
	t.Helper()
	for i, row := range rows {
		if row.Status != wantStatus {
			t.Fatalf("row %d status = %q, want %q", i, row.Status, wantStatus)
		}
		gotReason := ""
		if row.CancelReason != nil {
			gotReason = *row.CancelReason
		}
		if gotReason != wantReason {
			t.Fatalf("row %d cancel_reason = %q, want %q", i, gotReason, wantReason)
		}
	}
}

func fuMemberID(t *testing.T, client *laraveltest.Client, user models.User, firmID int64) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](client.Context(),
		"SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ? AND active", firmID, user.ID)
	if err != nil {
		t.Fatal(err)
	}
	return id
}

func fuAssign(t *testing.T, client *laraveltest.Client, admin models.User, oppID int64, memberID *int64) {
	t.Helper()
	client.ActingAs(&admin).WithoutRedirects().
		PatchJSON(fmt.Sprintf("%s/oportunidades/%d", funnelBoardPath, oppID), map[string]any{
			"title": "Atendimento inicial", "practice_area": "civel", "responsible_member_id": memberID,
		}).
		AssertStatus(302)
}

func fuActivityCount(t *testing.T, client *laraveltest.Client, firmID int64, action string, subjectID int64) int64 {
	t.Helper()
	n, err := db.SelectOne[int64](client.Context(),
		"SELECT count(*) FROM activity_log WHERE firm_id = ? AND action = ? AND subject_id = ?", firmID, action, subjectID)
	if err != nil {
		t.Fatal(err)
	}
	return n
}

func fuInstant(t *testing.T, text string) time.Time {
	t.Helper()
	ts, err := time.Parse(time.RFC3339, text)
	if err != nil {
		t.Fatal(err)
	}
	return ts
}

func fuDate(t *testing.T, text string) date.Date {
	t.Helper()
	d, err := date.Parse(text)
	if err != nil {
		t.Fatal(err)
	}
	return d
}

func assertFUSweep(t *testing.T, client *laraveltest.Client, at string, wantDue, wantCancelled int) {
	t.Helper()
	report, err := crmfollowups.Sweep(client.Context(), fuInstant(t, at))
	if err != nil {
		t.Fatal(err)
	}
	if report.Due != wantDue || report.Cancelled != wantCancelled {
		t.Fatalf("sweep(%s) = %+v, want due=%d cancelled=%d", at, report, wantDue, wantCancelled)
	}
}

func stepProp(cur any, key string) any {
	switch node := cur.(type) {
	case map[string]any:
		return node[key]
	case []any:
		idx, err := strconv.Atoi(key)
		if err != nil || idx < 0 || idx >= len(node) {
			return nil
		}
		return node[idx]
	default:
		return nil
	}
}

func inertiaPropAt(t *testing.T, res *webtest.Response, path string) any {
	t.Helper()
	var page struct {
		Props map[string]any `json:"props"`
	}
	if err := json.Unmarshal([]byte(res.Body), &page); err != nil {
		t.Fatal(err)
	}
	var cur any = page.Props
	for _, key := range strings.Split(path, ".") {
		cur = stepProp(cur, key)
	}
	return cur
}

func assertPropLen(t *testing.T, res *webtest.Response, path string, want int) {
	t.Helper()
	items, ok := inertiaPropAt(t, res, path).([]any)
	if !ok || len(items) != want {
		t.Fatalf("%s len = %v (ok=%v), want %d", path, len(items), ok, want)
	}
}
