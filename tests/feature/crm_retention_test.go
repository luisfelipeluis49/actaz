package feature_test

import (
	"context"
	"fmt"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestDueLeadsRollUpByOutcomeAndFirm(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	other := tests.FirmIn(t, e.client).Admin().Membership.FirmID
	lost, _ := retContact(t, ctx, e.firmID, "lost")
	open, _ := retContact(t, ctx, e.firmID, "open")
	otherID, _ := retContact(t, ctx, other, "open")
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 9, Day: 14}, 0)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 9, Day: 15}, 2)
	again, _ := retContact(t, ctx, e.firmID, "open")
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 9, Day: 15}, 1)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2027, Month: 9, Day: 15}, 0)
	assertDueLeadsRolledUp(t, e, other, otherID, lost, open, again)
}

func assertDueLeadsRolledUp(t *testing.T, e retEnv, other, otherID, lost, open, again int64) {
	t.Helper()
	ctx := e.client.Context()
	for _, id := range []int64{lost, open, again} {
		e.client.AssertDatabaseMissing("contacts", db.Values{"id": id, "firm_id": e.firmID})
	}
	e.client.AssertDatabaseHas("contacts", db.Values{"id": otherID, "firm_id": other})
	e.client.AssertDatabaseHas("crm_funnel_aggregates", db.Values{"firm_id": e.firmID, "outcome": "lost", "loss_reason": "sem_retorno", "count": 2})
	e.client.AssertDatabaseHas("crm_funnel_aggregates", db.Values{"firm_id": e.firmID, "outcome": "lost", "loss_reason": "preco", "count": 1})
	e.client.AssertDatabaseMissing("crm_funnel_aggregates", db.Values{"firm_id": other})
	assertRetActivity(t, ctx, e.firmID, lost, "crm.contact.erased", "lost_lead", false)
	assertRetActivity(t, ctx, e.firmID, open, "crm.contact.erased", "no_reply", false)
}

func TestErasureRetainsConflictEvidenceAndPurgesOnDueDate(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, oppID := retContact(t, ctx, e.firmID, "open")
	noEv, _ := retContact(t, ctx, e.firmID, "open")
	if ok, err := crmretention.RequestErasure(ctx, e.firmID, noEv, e.admin.ID); err != nil || !ok {
		t.Fatalf("RequestErasure(noEv) = %v, %v", ok, err)
	}
	assertRetActivity(t, ctx, e.firmID, noEv, "crm.contact.erased", "erasure_request", false)
	e.client.AssertDatabaseMissing("crm_conflict_records", db.Values{"firm_id": e.firmID})
	retInsertParty(t, ctx, e.firmID, oppID, "Parte de Teste", "52998224725")
	e.client.ActingAs(&e.admin).WithoutRedirects().PostJSON(erasurePath(cid), map[string]any{}).AssertRedirect("/erp/crm/contacts")
	assertRetActivity(t, ctx, e.firmID, cid, "crm.contact.erased", "erasure_request", true)
	assertRetainedPartyAndPurge(t, e)
}

func assertRetainedPartyAndPurge(t *testing.T, e retEnv) {
	t.Helper()
	ctx := e.client.Context()
	docEnc, _ := db.SelectOne[string](ctx, "SELECT opposing_parties->0->>'document' FROM crm_conflict_records WHERE firm_id = ? AND jsonb_array_length(opposing_parties) = 1", e.firmID)
	if got, _ := crypt.DecryptString(ctx, docEnc); got != "52998224725" {
		t.Fatalf("retained doc = %q", got)
	}
	_, scr := retContact(t, ctx, e.firmID, "open")
	e.client.ActingAs(&e.admin).PostJSON(fmt.Sprintf("/erp/crm/funil/oportunidades/%d/partes-contrarias", scr), map[string]any{"party_name": "Pessoa de Teste"}).AssertOK()
	purge := crmretention.AddYearsCC132(date.Today(ctx), 5)
	if _, err := crmretention.SweepFirm(ctx, e.firmID, purge.AddDays(-1)); err != nil {
		t.Fatalf("SweepFirm(purge-1): %v", err)
	}
	e.client.AssertDatabaseHas("crm_conflict_records", db.Values{"firm_id": e.firmID, "purge_on": purge})
	mustSweep(t, ctx, e.firmID, purge, 0)
	e.client.AssertDatabaseMissing("crm_conflict_records", db.Values{"firm_id": e.firmID, "purge_on": purge})
}

func TestErasingALeadCancelsItsCollectionScheduleWithoutQueuing(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	mid := retMemberID(t, ctx, e.firmID, e.admin.ID)
	leadID, _ := retContact(t, ctx, e.firmID, "open")
	tid := retInsertTitle(t, ctx, e.firmID, mid, &leadID, nil, "aberto")
	_, _ = db.Exec(ctx, "INSERT INTO collection_reminders (firm_id, title_id, sequence, due_on, status, active, created_at, updated_at) VALUES (?, ?, 1, '2027-02-09', 'sem_destinatario', true, now(), now())", e.firmID, tid)
	if ok, _ := crmretention.RequestErasure(ctx, e.firmID, leadID, e.admin.ID); ok {
		t.Fatal("open title must block erasure")
	}
	assertRetActivity(t, ctx, e.firmID, leadID, "crm.contact.erasure_refused", "erasure_request", false)
	retSetTitleStatus(t, ctx, tid, "cancelado")
	if ok, _ := crmretention.RequestErasure(ctx, e.firmID, leadID, e.admin.ID); !ok {
		t.Fatal("cancelled title should allow erasure")
	}
	if activeCount, _ := db.SelectOne[int64](ctx, "SELECT count(*) FROM collection_reminders WHERE firm_id = ? AND title_id = ? AND active = true", e.firmID, tid); activeCount != 0 {
		t.Fatalf("active reminders = %d, want 0", activeCount)
	}
}

func TestClientRequiresClosedCasesAndIsAnonymizedOnDueDate(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, oppID := retContact(t, ctx, e.firmID, "won")
	_, _ = db.Exec(ctx, "UPDATE contacts SET contract_mandate_ended_on = '2027-05-20' WHERE firm_id = ? AND id = ?", e.firmID, cid)
	_, _ = db.Exec(ctx, "INSERT INTO domicilio_clients (firm_id, contact_id, legal_name, cnpj) VALUES (?, ?, 'Pessoa de Teste', '12345678000195')", e.firmID, cid)
	retInsertParty(t, ctx, e.firmID, oppID, "Parte de Teste", "12345678000195")
	e.client.ActingAs(&e.admin).PostJSON(erasurePath(cid), map[string]any{}).AssertUnprocessable()
	assertRetActivity(t, ctx, e.firmID, cid, "crm.contact.erasure_refused", "erasure_request", false)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2032, Month: 5, Day: 20}, 0)
	_, _ = db.Exec(ctx, "INSERT INTO legal_cases (firm_id, contact_id, title, status, opened_on, closed_on, opposing_party, created_at, updated_at) VALUES (?, ?, 'Proc', 'closed', '2024-05-20', '2027-05-20', 'Parte do processo', now(), now())", e.firmID, cid)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2032, Month: 5, Day: 19}, 0)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2032, Month: 5, Day: 20}, 1)
	assertRetActivity(t, ctx, e.firmID, cid, "crm.contact.anonymized", "client_closed", true)
	e.client.AssertDatabaseHas("contacts", db.Values{"firm_id": e.firmID, "id": cid, "name": "Cliente anonimizado", "email": nil})
	e.client.AssertDatabaseMissing("opportunities", db.Values{"firm_id": e.firmID, "contact_id": cid})
}

func TestCaseOnlyOpenTitleBlocksClientSweep(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	mid := retMemberID(t, ctx, e.firmID, e.admin.ID)
	cid, caseID := retClosedClient(t, ctx, e.firmID)
	retInsertTitle(t, ctx, e.firmID, mid, nil, &caseID, "aberto")
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2040, Month: 1, Day: 1}, 0)
	e.client.AssertDatabaseHas("contacts", db.Values{"firm_id": e.firmID, "id": cid, "anonymized_at": nil})
}

func TestNonfinalChargeOnASettledTitleBlocksClientSweep(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	mid := retMemberID(t, ctx, e.firmID, e.admin.ID)
	cid, caseID := retClosedClient(t, ctx, e.firmID)
	tid := retInsertTitle(t, ctx, e.firmID, mid, &cid, &caseID, "quitado")
	accID, _ := db.SelectOne[int64](ctx, "INSERT INTO finance_accounts (firm_id, kind, name, opened_on) VALUES (?, 'banco', 'Conta', '2019-01-01') RETURNING id", e.firmID)
	connID, _ := db.SelectOne[int64](ctx, "INSERT INTO payment_provider_connections (firm_id, provider, environment, credentials_encrypted, webhook_token_encrypted, settlement_account_id, created_by, created_at, updated_at) VALUES (?, 'asaas', 'sandbox', 'enc', 'tok', ?, ?, now(), now()) RETURNING id", e.firmID, accID, mid)
	if _, err := db.Exec(ctx, "INSERT INTO finance_charges (firm_id, connection_id, title_id, contact_id, provider, kind, generic_description, status, amount_cents, due_on, created_at, updated_at) VALUES (?, ?, ?, ?, 'asaas', 'pix', 'Honorários', 'cancelamento_pendente', 20000, '2019-02-01', now(), now())", e.firmID, connID, tid, cid); err != nil {
		t.Fatalf("insert charge: %v", err)
	}
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2040, Month: 1, Day: 1}, 0)
	e.client.AssertDatabaseHas("contacts", db.Values{"firm_id": e.firmID, "id": cid, "anonymized_at": nil})
}

func TestOpposingDebtorFeeEventBlocksClientSweep(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, caseID := retClosedClient(t, ctx, e.firmID)
	mid := retMemberID(t, ctx, e.firmID, e.admin.ID)
	if _, err := db.Exec(ctx, "INSERT INTO case_fee_events (firm_id, legal_case_id, opposing_contact_id, event_kind, stage, amount_cents, recognition_on, created_by) VALUES (?, ?, ?, 'sucumbencia', 'previsao_condicional', 5000, '2019-01-01', ?)", e.firmID, caseID, cid, mid); err != nil {
		t.Fatalf("insert case_fee_events: %v", err)
	}
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2040, Month: 1, Day: 1}, 0)
	e.client.AssertDatabaseHas("contacts", db.Values{"firm_id": e.firmID, "id": cid, "anonymized_at": nil})
}

func TestClientWithoutConflictEvidenceCreatesNoRecord(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, _ := retContact(t, ctx, e.firmID, "won")
	_, _ = db.Exec(ctx, "UPDATE contacts SET contract_mandate_ended_on = '2027-05-20' WHERE firm_id = ? AND id = ?", e.firmID, cid)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2032, Month: 5, Day: 20}, 0)
	e.client.AssertDatabaseMissing("crm_conflict_records", db.Values{"firm_id": e.firmID})
}

func TestSealedCaseCounterpartiesAreNotCopiedIntoTheClientRegistry(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, _ := retContact(t, ctx, e.firmID, "won")
	_, _ = db.Exec(ctx, "UPDATE contacts SET contract_mandate_ended_on = '2027-05-20' WHERE firm_id = ? AND id = ?", e.firmID, cid)
	_, _ = db.Exec(ctx, "INSERT INTO legal_cases (firm_id, contact_id, title, is_sealed, status, opened_on, closed_on, opposing_party, created_at, updated_at) VALUES (?, ?, 'Sigiloso', true, 'closed', '2020-03-15', '2027-05-20', 'Parte Reservada', now(), now())", e.firmID, cid)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2032, Month: 5, Day: 20}, 1)
	encNames, _ := db.SelectOne[string](ctx, "SELECT opposing_party_names FROM crm_conflict_records WHERE firm_id = ? AND kind = 'ex_cliente'", e.firmID)
	if dec, _ := crypt.DecryptString(ctx, encNames); dec != "[]" {
		t.Fatalf("sealed party leaked: %s", dec)
	}
}

func TestEngagementYearsIncludeTheClosureAndAreCappedAtIt(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	cid, _ := retContact(t, ctx, e.firmID, "won")
	_, _ = db.Exec(ctx, "UPDATE contacts SET contract_mandate_ended_on = '2020-03-15' WHERE firm_id = ? AND id = ?", e.firmID, cid)
	_, _ = db.Exec(ctx, "INSERT INTO legal_cases (firm_id, contact_id, title, status, closed_on, created_at, updated_at) VALUES (?, ?, 'Encerrado', 'closed', '2020-03-15', '2026-04-01 12:00+00', now())", e.firmID, cid)
	mustSweep(t, ctx, e.firmID, date.Date{Year: 2025, Month: 3, Day: 15}, 1)
	s, _ := db.SelectOne[int](ctx, "SELECT engagement_start_year FROM crm_conflict_records WHERE firm_id = ? AND kind = 'ex_cliente'", e.firmID)
	end, _ := db.SelectOne[int](ctx, "SELECT engagement_end_year FROM crm_conflict_records WHERE firm_id = ? AND kind = 'ex_cliente'", e.firmID)
	if s != 2020 || end != 2020 {
		t.Fatalf("years = (%d, %d), want (2020, 2020)", s, end)
	}
}

func TestConflictRecordKindRequiresTheMatchingPurgeDate(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	if err := db.Transaction(ctx, func(txCtx context.Context) error {
		_, err := db.Exec(txCtx, "INSERT INTO crm_conflict_records (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind) VALUES (?, 'n', '[]', 'n', CURRENT_DATE, CURRENT_DATE, NULL, 'ex_lead')", e.firmID)
		return err
	}); err == nil {
		t.Fatal("expected ex_lead with NULL purge_on to fail CHECK")
	}
	if err := db.Transaction(ctx, func(txCtx context.Context) error {
		_, err := db.Exec(txCtx, "INSERT INTO crm_conflict_records (firm_id, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, kind) VALUES (?, 'n', '[]', 'n', CURRENT_DATE, CURRENT_DATE, CURRENT_DATE + 1, 'ex_cliente')", e.firmID)
		return err
	}); err == nil {
		t.Fatal("expected ex_cliente with non-NULL purge_on to fail CHECK")
	}
}

func TestErasureAndConflictRecordsAreRoleAndTenantScoped(t *testing.T) {
	t.Parallel()
	e := seedRetEnv(t)
	ctx := e.client.Context()
	other := tests.FirmIn(t, e.client).Admin().Membership.FirmID
	cid, _ := retContact(t, ctx, e.firmID, "open")
	foreign, _ := retContact(t, ctx, other, "open")
	p := date.Date{Year: 2032, Month: 9, Day: 15}
	retInsertConflictRecord(t, ctx, e.firmID, "ex_lead", "Lead arquivado", &p)
	retInsertConflictRecord(t, ctx, e.firmID, "ex_cliente", "Cliente arquivado", nil)
	rec := retInsertConflictRecord(t, ctx, other, "ex_lead", "Nome", &p)
	tests.AssertForbidden(t, e.client.ActingAs(&e.collab).PostJSON(erasurePath(cid), map[string]any{}))
	tests.AssertForbidden(t, e.client.ActingAs(&e.sup).PostJSON(erasurePath(cid), map[string]any{}))
	tests.AssertForbidden(t, e.client.ActingAs(&e.lawyer).Get("/erp/crm/registros-de-conflito"))
	tests.AssertInertia(t, tests.Visit(e.client.ActingAs(&e.admin)).Get("/erp/crm/registros-de-conflito"), "Erp/Crm/ConflictRecords", map[string]any{"records.0.kind": "ex_cliente", "records.1.kind": "ex_lead"})
	e.client.ActingAs(&e.admin).Get(fmt.Sprintf("/erp/crm/registros-de-conflito/%d", rec)).AssertNotFound()
	e.client.ActingAs(&e.admin).PostJSON(erasurePath(foreign), map[string]any{}).AssertNotFound()
	e.client.ActingAs(&e.lawyer).WithoutRedirects().PostJSON(erasurePath(cid), map[string]any{}).AssertRedirect("/erp/crm/contacts")
}
