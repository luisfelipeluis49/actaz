package feature_test

import (
	"context"
	"encoding/json"
	"fmt"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/tests"
)

type retEnv struct {
	client *laraveltest.Client
	firmID int64
	admin  models.User
	lawyer models.User
	collab models.User
	sup    models.User
}

func seedRetEnv(t *testing.T) retEnv {
	t.Helper()
	client := tests.New(t).Seed()
	firmID, _ := db.SelectOne[int64](client.Context(), "SELECT id FROM firms WHERE slug = 'gammaro-goncalves'")

	return retEnv{
		client: client, firmID: firmID,
		admin:  userByEmail(t, client, "admin@gammarogoncalves.com.br"),
		lawyer: userByEmail(t, client, "autonomo@gammarogoncalves.com.br"),
		collab: userByEmail(t, client, "colaborador@gammarogoncalves.com.br"),
		sup:    userByEmail(t, client, "supervisionado@gammarogoncalves.com.br"),
	}
}

func retContact(t *testing.T, ctx context.Context, firmID int64, status string) (int64, int64) {
	t.Helper()
	cid, err := db.SelectOne[int64](ctx,
		`INSERT INTO contacts (firm_id, name, contact_type, status, source, created_at, updated_at)
		 VALUES (?, 'Pessoa de Teste', 'lead', 'active', 'manual', '2027-03-15 12:00+00', '2027-03-15 12:00+00') RETURNING id`, firmID)
	if err != nil {
		t.Fatalf("insert contact: %v", err)
	}
	oppID, err := db.SelectOne[int64](ctx, retOppSQL, firmID, cid, firmID, status)
	if err != nil {
		t.Fatalf("insert opportunity: %v", err)
	}
	return cid, oppID
}

const retOppSQL = `INSERT INTO opportunities (firm_id, contact_id, title, stage_id, status, created_at, lost_at, won_at, loss_reason)
	SELECT ?, ?, 'Atendimento inicial', id, kind, '2027-03-15 12:00+00',
	       CASE WHEN kind = 'lost' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
	       CASE WHEN kind = 'won' THEN TIMESTAMPTZ '2027-03-15 12:00+00' END,
	       CASE WHEN kind = 'lost' THEN 'preco' END
	FROM funnel_stages WHERE firm_id = ? AND kind = ? ORDER BY position LIMIT 1 RETURNING id`

func retClosedClient(t *testing.T, ctx context.Context, firmID int64) (int64, int64) {
	t.Helper()
	cid, _ := retContact(t, ctx, firmID, "won")
	_, _ = db.Exec(ctx, "UPDATE contacts SET contact_type = 'client', contract_mandate_ended_on = '2019-01-01' WHERE firm_id = ? AND id = ?", firmID, cid)
	caseID, err := db.SelectOne[int64](ctx,
		`INSERT INTO legal_cases (firm_id, contact_id, title, status, opened_on, closed_on, created_at, updated_at)
		 VALUES (?, ?, 'Processo encerrado', 'closed', '2010-01-01', '2019-01-01', now(), now()) RETURNING id`,
		firmID, cid)
	if err != nil {
		t.Fatalf("insert closed case: %v", err)
	}

	return cid, caseID
}

func retInsertTitle(t *testing.T, ctx context.Context, firmID, memberID int64, contactID, caseID *int64, status string) int64 {
	t.Helper()
	catID, _ := db.SelectOne[int64](ctx, "SELECT id FROM finance_categories WHERE firm_id = ? AND code = 'honorarios_contratuais'", firmID)
	enc, _ := crypt.EncryptString(ctx, "Honorários")
	tid, err := db.SelectOne[int64](ctx,
		`INSERT INTO finance_titles (firm_id, kind, category_id, description, issued_on, due_on, competence_month, amount_cents, status, created_by, created_at)
		 VALUES (?, 'receber', ?, ?, '2027-02-01', '2027-02-08', '2027-02-01', 10000, 'aberto', ?, now()) RETURNING id`,
		firmID, catID, enc, memberID)
	if err != nil {
		t.Fatalf("insert title: %v", err)
	}
	if status != "aberto" {
		retSetTitleStatus(t, ctx, tid, status)
	}
	if _, err = db.Exec(ctx, "INSERT INTO finance_title_links (firm_id, title_id, contact_id, legal_case_id) VALUES (?, ?, ?, ?)", firmID, tid, contactID, caseID); err != nil {
		t.Fatalf("insert title link: %v", err)
	}
	return tid
}

func retSetTitleStatus(t *testing.T, ctx context.Context, tid int64, status string) {
	t.Helper()
	err := db.Transaction(ctx, func(txCtx context.Context) error {
		if _, err := db.Exec(txCtx, "SELECT set_config('actaz.finance_title_status', 'on', true)"); err != nil {
			return err
		}
		if status == "cancelado" {
			_, err := db.Exec(txCtx, "UPDATE finance_titles SET status = 'cancelado', cancellation_reason_encrypted = 'enc' WHERE id = ?", tid)
			return err
		}
		_, err := db.Exec(txCtx, "UPDATE finance_titles SET status = ? WHERE id = ?", status, tid)

		return err
	})
	if err != nil {
		t.Fatalf("set title status(%s): %v", status, err)
	}
}

func retInsertConflictRecord(t *testing.T, ctx context.Context, firmID int64, kind, name string, purgeOn *date.Date) int64 {
	t.Helper()
	nameEnc, _ := crypt.EncryptString(ctx, name)
	oppEnc, _ := crypt.EncryptString(ctx, "[]")
	id, err := db.SelectOne[int64](ctx,
		`INSERT INTO crm_conflict_records
		 (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
		 VALUES (?, ?, '[]', ?, '2027-03-15', '2027-09-15', ?, ?) RETURNING id`,
		firmID, nameEnc, oppEnc, purgeOn, kind)
	if err != nil {
		t.Fatalf("insert conflict record: %v", err)
	}

	return id
}

func retInsertParty(t *testing.T, ctx context.Context, firmID, oppID int64, name, doc string) {
	t.Helper()
	var docEnc, idx *string
	if doc != "" {
		e, _ := crypt.EncryptString(ctx, doc)
		i, _ := crmconflicts.DocumentIndex(ctx, firmID, doc)
		docEnc, idx = &e, &i
	}
	_, err := db.Exec(ctx,
		`INSERT INTO opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
		 VALUES (?, ?, ?, ?, ?, ?)`,
		firmID, oppID, name, crmconflicts.NormalizeName(name), docEnc, idx)
	if err != nil {
		t.Fatalf("insert opposing party: %v", err)
	}
}

func assertRetActivity(t *testing.T, ctx context.Context, firmID, subjectID int64, action, basis string, kept bool) {
	t.Helper()
	raw, err := db.SelectOne[string](ctx,
		"SELECT metadata::text FROM activity_log WHERE firm_id = ? AND subject_id = ? AND action = ? ORDER BY id DESC LIMIT 1",
		firmID, subjectID, action)
	if err != nil {
		t.Fatalf("activity(%s, %d): %v", action, subjectID, err)
	}
	var got map[string]any
	_ = json.Unmarshal([]byte(raw), &got)
	if got["basis"] != basis || got["conflict_record_kept"] != kept {
		t.Fatalf("activity %s = %v, want basis=%s kept=%v", action, got, basis, kept)
	}
}

func mustSweep(t *testing.T, ctx context.Context, firmID int64, on date.Date, want int64) {
	t.Helper()
	got, err := crmretention.SweepFirm(ctx, firmID, on)
	if err != nil {
		t.Fatalf("SweepFirm(%s): %v", on, err)
	}
	if got != want {
		t.Fatalf("SweepFirm(%s) = %d, want %d", on, got, want)
	}
}

func erasurePath(id int64) string { return fmt.Sprintf("/erp/crm/contatos/%d/eliminacao", id) }

func retMemberID(t *testing.T, ctx context.Context, firmID, userID int64) int64 {
	t.Helper()
	id, _ := db.SelectOne[int64](ctx, "SELECT id FROM firm_user WHERE firm_id = ? AND user_id = ?", firmID, userID)
	return id
}
