package feature_test

import (
	"context"
	"encoding/json"
	"fmt"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/jobs"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/support/sealed"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestFormerClientConflictScreeningIsFirmScoped(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	other := tests.FirmIn(t, e.client).Admin().Membership.FirmID
	_, oppID := retContact(t, ctx, e.firmID, "open")
	retInsertConflictRecord(t, ctx, other, "ex_cliente", "Cliente Confidencial", nil)
	retInsertParty(t, ctx, e.firmID, oppID, "Cliente Confidencial", "")
	res := e.client.ActingAs(&e.admin).PostJSON(fmt.Sprintf("/erp/crm/funil/oportunidades/%d/verificacoes-de-conflito", oppID), map[string]any{}).AssertOK()
	var body struct{ Report struct{ Hits []any } }
	_ = json.Unmarshal([]byte(res.Body), &body)
	if len(body.Report.Hits) != 0 {
		t.Fatalf("hits = %d, want 0", len(body.Report.Hits))
	}
}

func TestPlainDeletesPreserveEvidence(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	p := date.Date{Year: 2032, Month: 9, Day: 15}
	rec := retInsertConflictRecord(t, ctx, e.firmID, "ex_lead", "Nome", &p)
	for _, q := range []string{
		"DELETE FROM contact_consents WHERE firm_id = ?",
		"DELETE FROM contact_interactions WHERE firm_id = ?",
		"DELETE FROM conflict_clearances WHERE firm_id = ?",
	} {
		if err := db.Transaction(ctx, func(txCtx context.Context) error { _, err := db.Exec(txCtx, q, e.firmID); return err }); err == nil {
			t.Fatalf("expected plain delete to fail: %s", q)
		}
	}
	assertPlainDeleteFails(t, ctx, "DELETE FROM crm_conflict_records WHERE firm_id = ? AND id = ?", e.firmID, rec)
}

func assertPlainDeleteFails(t *testing.T, ctx context.Context, q string, args ...any) {
	t.Helper()
	if err := db.Transaction(ctx, func(txCtx context.Context) error { _, err := db.Exec(txCtx, q, args...); return err }); err == nil {
		t.Fatalf("expected plain delete to fail: %s", q)
	}
}

func TestRotatesExClientConflictSecretsAndIndexes(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	ctx := client.Context()
	firm := newFirm(t, ctx, "ret-rot")
	id := seedRotatableConflictRecord(t, ctx, firm, old, "ex_cliente", "52998224725", "12345678000195", nil)
	if _, err := sealed.Rotate(ctx, sealed.Options{Services: crmretention.KeyRotators()}); err != nil {
		t.Fatalf("Rotate: %v", err)
	}
	wantSubjIdx := sealed.Index(current.Keys()[0], sealed.LabelConflictDocument, firm, "52998224725")
	if got := stored(t, ctx, "subject_document_index", "crm_conflict_records", id); got != wantSubjIdx {
		t.Fatalf("subject_document_index = %q, want %q", got, wantSubjIdx)
	}
	oppIdx, _ := db.SelectOne[string](ctx, "SELECT opposing_parties->0->>'document_index' FROM crm_conflict_records WHERE id = ?", id)
	wantOppIdx := sealed.Index(current.Keys()[0], sealed.LabelConflictDocument, firm, "12345678000195")
	if oppIdx != wantOppIdx {
		t.Fatalf("opposing_parties[0].document_index = %q, want %q", oppIdx, wantOppIdx)
	}
}

func seedRotatableConflictRecord(t *testing.T, ctx context.Context, firm int64, old *crypt.Encrypter, kind, subjDoc, oppDoc string, purgeOn *date.Date) int64 {
	t.Helper()
	partiesJSON, _ := json.Marshal([]map[string]any{{
		"name_key": "outra pessoa", "document": old.EncryptString(oppDoc), "document_index": "old-opp-idx",
	}})

	return insertID(t, ctx,
		`INSERT INTO crm_conflict_records (firm_id, subject_name, subject_document, subject_document_index, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind)
		 VALUES (?, ?, ?, 'old-subj-idx', ?::jsonb, ?, '2027-03-15', '2032-09-15', ?, ?)`,
		firm, old.EncryptString("Nome"), old.EncryptString(subjDoc), string(partiesJSON), old.EncryptString(`["Outra pessoa"]`), purgeOn, kind)
}

func TestClientTypeTakesPrecedenceOverLeadOutcomes(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, _ := retContact(t, ctx, e.firmID, "lost")
	_, _ = db.Exec(ctx, "UPDATE contacts SET contact_type = 'client' WHERE firm_id = ? AND id = ?", e.firmID, cid)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2028, Month: 1, Day: 1}, 0)
	e.client.AssertDatabaseHas("contacts", db.Values{"firm_id": e.firmID, "id": cid})
}

func TestClientAnonymizationWaitsForFeeEventsAndRule23Retention(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, caseID := retClosedClient(t, ctx, e.firmID)
	mid := retMemberID(t, ctx, e.firmID, e.admin.ID)
	evID, _ := db.SelectOne[int64](ctx, "INSERT INTO case_fee_events (firm_id, legal_case_id, client_contact_id, event_kind, stage, amount_cents, recognition_on, created_by) VALUES (?, ?, ?, 'contratual', 'previsao_condicional', 10000, '2019-01-01', ?) RETURNING id", e.firmID, caseID, cid, mid)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2024, Month: 1, Day: 1}, 0)
	_, _ = db.Exec(ctx, "UPDATE case_fee_events SET stage = 'cancelado', cancel_reason_encrypted = 'enc' WHERE id = ?", evID)
	seedRule23Entry(t, ctx, e.firmID, mid, cid, caseID)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2025, Month: 1, Day: 1}, 0)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 1, Day: 1}, 1)
	e.client.AssertDatabaseHas("contacts", db.Values{"firm_id": e.firmID, "id": cid, "name": "Cliente anonimizado"})
}

func seedRule23Entry(t *testing.T, ctx context.Context, firmID, mid, cid, caseID int64) {
	t.Helper()
	_ = retInsertTitle(t, ctx, firmID, mid, &cid, &caseID, "quitado")
	accID, _ := db.SelectOne[int64](ctx, "INSERT INTO finance_accounts (firm_id, kind, name, opened_on) VALUES (?, 'banco', 'Conta', '2019-01-01') RETURNING id", firmID)
	catID, _ := db.SelectOne[int64](ctx, "SELECT id FROM finance_categories WHERE firm_id = ? AND code = 'honorarios_contratuais'", firmID)
	entryID, _ := db.SelectOne[int64](ctx, "INSERT INTO finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by) VALUES (?, ?, ?, 10000, 'entrada', '2021-06-01', '2021-06-01', 'enc', ?) RETURNING id", firmID, accID, catID, mid)
	if _, err := db.Exec(ctx, "INSERT INTO finance_entry_links (firm_id, entry_id, contact_id, legal_case_id) VALUES (?, ?, ?, ?)", firmID, entryID, cid, caseID); err != nil {
		t.Fatalf("insert entry link: %v", err)
	}
}

func TestLeadDueDatesUseLatestLossAndInteraction(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, oppID := retContact(t, ctx, e.firmID, "open")
	sum, _ := crypt.EncryptString(ctx, "Retorno")
	_, _ = db.Exec(ctx, "INSERT INTO contact_interactions (firm_id, contact_id, opportunity_id, author_user_id, kind, direction, occurred_at, summary) VALUES (?, ?, ?, ?, 'email', 'saida', '2027-04-20 12:00+00', ?)", e.firmID, cid, oppID, e.admin.ID, sum)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 10, Day: 19}, 0)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 10, Day: 20}, 1)
}

func TestRetentionJobPurgesOnlyDueConflictRecords(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	other := tests.FirmIn(t, e.client).Admin().Membership.FirmID
	today := date.Today(ctx)
	tomorrow := today.AddDays(1)
	retInsertConflictRecord(t, ctx, e.firmID, "ex_lead", "Nome", &today)
	retInsertConflictRecord(t, ctx, other, "ex_lead", "Nome", &tomorrow)
	retInsertConflictRecord(t, ctx, e.firmID, "ex_cliente", "Nome", nil)
	if err := (jobs.ApplyCrmRetention{}).Handle(ctx); err != nil {
		t.Fatalf("ApplyCrmRetention: %v", err)
	}
	e.client.AssertDatabaseMissing("crm_conflict_records", db.Values{"firm_id": e.firmID, "kind": "ex_lead"})
	e.client.AssertDatabaseHas("crm_conflict_records", db.Values{"firm_id": other, "purge_on": tomorrow})
	mustSweep(t, ctx, e.firmID, crmretention.AddYearsCC132(today, 20), 0)
	e.client.AssertDatabaseHas("crm_conflict_records", db.Values{"firm_id": e.firmID, "kind": "ex_cliente", "purge_on": nil})
}

func TestRotatedConflictDocumentsMatchWithOnlyTheCurrentKey(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	ctx := client.Context()
	firm := newFirm(t, ctx, "ret-match")
	p := date.Date{Year: 2032, Month: 9, Day: 15}
	seedRotatableConflictRecord(t, ctx, firm, old, "ex_lead", "52998224725", "12345678000195", &p)
	if _, err := sealed.Rotate(ctx, sealed.Options{Services: crmretention.KeyRotators()}); err != nil {
		t.Fatalf("Rotate: %v", err)
	}
	idx1 := sealed.Index(current.Keys()[0], sealed.LabelConflictDocument, firm, "52998224725")
	idx2 := sealed.Index(current.Keys()[0], sealed.LabelConflictDocument, firm, "12345678000195")
	c1, _ := db.SelectOne[int64](ctx, "SELECT count(*) FROM crm_conflict_records WHERE firm_id = ? AND subject_document_index = ?", firm, idx1)
	c2, _ := db.SelectOne[int64](ctx, "SELECT count(*) FROM crm_conflict_records WHERE firm_id = ? AND opposing_parties->0->>'document_index' = ?", firm, idx2)
	if c1 != 1 || c2 != 1 {
		t.Fatalf("rotated index counts = (%d, %d), want (1, 1)", c1, c2)
	}
}

func TestMergedLeadRetentionUsesMovedInteractionAndOpposingParty(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	src, oppID := retContact(t, ctx, e.firmID, "open")
	tgt, _ := retContact(t, ctx, e.firmID, "open")
	sum, _ := crypt.EncryptString(ctx, "Contato por e-mail")
	_, _ = db.Exec(ctx, "INSERT INTO contact_interactions (firm_id, contact_id, opportunity_id, author_user_id, kind, direction, occurred_at, summary) VALUES (?, ?, ?, ?, 'email', 'saida', '2027-04-15 12:00+00', ?)", e.firmID, src, oppID, e.admin.ID, sum)
	retInsertParty(t, ctx, e.firmID, oppID, "Parte de Teste", "")
	e.client.ActingAs(&e.admin).WithoutRedirects().PostJSON(fmt.Sprintf("/erp/crm/contatos/%d/mesclar", src), map[string]any{"target_contact_id": tgt}).AssertRedirect(fmt.Sprintf("/erp/crm/contacts/%d", tgt))
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 10, Day: 14}, 0)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 10, Day: 15}, 1)
	assertRetActivity(t, ctx, e.firmID, tgt, "crm.contact.erased", "no_reply", true)
	e.client.AssertDatabaseHas("crm_conflict_records", db.Values{"firm_id": e.firmID})
}

func TestErasingALeadKeepsDocumentsUnderLegalHoldOrInsideTheirRetention(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	leadID, _ := retContact(t, ctx, e.firmID, "open")
	ids := seedRetentionVaultDocs(t, ctx, e.firmID, leadID, e.admin.ID)
	if ok, err := crmretention.RequestErasure(ctx, e.firmID, leadID, e.admin.ID); err != nil || !ok {
		t.Fatalf("RequestErasure = %v, %v", ok, err)
	}
	for i, want := range []bool{true, false, false} {
		got, _ := db.SelectOne[bool](ctx, "SELECT erased_at IS NOT NULL FROM vault_documents WHERE id = ?", ids[i])
		if got != want {
			t.Fatalf("doc[%d] erased = %v, want %v", i, got, want)
		}
	}
	if unlinked, _ := db.SelectOne[int64](ctx, "SELECT count(*) FROM vault_documents WHERE id IN (?, ?) AND contact_id IS NULL", ids[1], ids[2]); unlinked != 2 {
		t.Fatalf("unlinked = %d, want 2", unlinked)
	}
}

func seedRetentionVaultDocs(t *testing.T, ctx context.Context, firmID, leadID, actorID int64) []int64 {
	t.Helper()
	var ids []int64
	for _, title := range []string{"Sem trava", "Em litígio", "Guarda vigente"} {
		doc, err := vault.StoreBytes(ctx, firmID, vault.NewDocument{
			Title: title, Kind: "other", ContactID: &leadID, UploadedByID: &actorID, RecordUpload: true,
		}, []byte("%PDF-1.7\n%binary\n%%EOF"))
		if err != nil {
			t.Fatalf("StoreBytes(%s): %v", title, err)
		}
		ids = append(ids, doc.ID)
	}
	_, _ = db.Exec(ctx, "UPDATE vault_documents SET legal_hold = TRUE WHERE id = ?", ids[1])
	_, _ = db.Exec(ctx, "UPDATE vault_documents SET retention_ends_on = CURRENT_DATE + 30 WHERE id = ?", ids[2])

	return ids
}
