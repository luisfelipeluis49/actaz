package feature_test

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/processmonitoring"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/stallperiods"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestASealedCaseIsNotMonitoredAndStaysHiddenFromUsersOutsideItsAllowList(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	sealedCase := w.newCase(pmCaseNumber, w.lawyer)
	id := pmEnableMust(t, w, sealedCase, "fake")
	w.fake.Add(pmCNJDigits, pmMovement("s-1", 1_790_000_000, pmSecretText))
	limiter, _ := pmLimiter()
	pmSweepMust(t, w, limiter)
	w.fake.Add(pmCNJDigits, pmMovement("s-2", 1_790_100_000, "Novo despacho"))
	pmMakeDue(t, w.ctx(), id)
	pmSweepMust(t, w, limiter)

	sealCaseStrictWithoutLawyer(t, w, &sealedCase)
	assertSealedSkippedAndHidden(t, w, sealedCase, id)
}

func sealCaseStrictWithoutLawyer(t *testing.T, w pmWorld, lc *models.LegalCase) {
	t.Helper()
	if err := legalcase.Seal(w.ctx(), lc, w.admin.User.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(w.ctx(), "UPDATE legal_cases SET strict_seal = TRUE WHERE id = ?", lc.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(w.ctx(), "DELETE FROM case_members WHERE legal_case_id = ? AND user_id = ?", lc.ID, w.lawyer.User.ID); err != nil {
		t.Fatal(err)
	}
	if _, err := processmonitoring.Enable(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, lc, "fake"); err == nil {
		t.Fatal("expected sealed case enable to fail")
	}
}

func assertSealedSkippedAndHidden(t *testing.T, w pmWorld, sealedCase models.LegalCase, id int64) {
	t.Helper()
	before := pmMovementCount(t, w.ctx(), id, "nova") + pmMovementCount(t, w.ctx(), id, "lida")
	w.fake.Add(pmCNJDigits, pmMovement("s-3", 1_790_200_000, "Despacho depois do sigilo"))
	pmMakeDue(t, w.ctx(), id)
	limiter, _ := pmLimiter()
	if pmSweepMust(t, w, limiter).Checked != 0 {
		t.Fatal("sealed case must be skipped in sweep")
	}
	if pmMovementCount(t, w.ctx(), id, "nova")+pmMovementCount(t, w.ctx(), id, "lida") != before {
		t.Fatal("sealed case must not gain movements")
	}
	mID, _ := db.SelectOne[int64](w.ctx(), "SELECT id FROM process_movements WHERE monitor_id = ? AND status = 'nova'", id)
	w.as(w.lawyer).PostJSON(fmt.Sprintf("/erp/juridico/cases/%d/andamentos/%d/triagem", sealedCase.ID, mID), map[string]any{"revision": "1"}).AssertNotFound()
	w.as(w.lawyer).Get(fmt.Sprintf("/erp/juridico/cases/%d", sealedCase.ID)).AssertNotFound()
}

func TestAnotherFirmsAdminGetsA404ForEveryRoute(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	lc := w.newCase(pmCaseNumber, w.lawyer)
	id := pmEnableMust(t, w, lc, "fake")
	w.fake.Add(pmCNJDigits, pmMovement("m-1", 1_790_000_000, "Despacho"))
	limiter, _ := pmLimiter()
	pmSweepMust(t, w, limiter)
	assertFirmBGets404(t, w, lc.ID, id)
}

func assertFirmBGets404(t *testing.T, w pmWorld, caseID, monitorID int64) {
	t.Helper()
	ref := pmMonitorOf(t, w.ctx(), caseID)
	mID, _ := db.SelectOne[int64](w.ctx(), "SELECT id FROM process_movements WHERE monitor_id = ?", monitorID)
	clientB := w.firmB.Client.ActingAs(&w.adminB.User)
	clientB.PostJSON(fmt.Sprintf("%s/%d/desativar", pmIndexPath, monitorID), map[string]any{"revision": fmt.Sprintf("%d", ref.Revision)}).AssertNotFound()
	clientB.PostJSON(pmIndexPath, map[string]any{"legal_case_id": fmt.Sprintf("%d", caseID)}).AssertNotFound()
	clientB.PostJSON(fmt.Sprintf("/erp/juridico/cases/%d/andamentos/%d/leitura", caseID, mID), map[string]any{"revision": "1"}).AssertNotFound()
	if rows, err := processmonitoring.MonitorsVisibleTo(w.ctx(), w.adminB.User.ID, w.firmB.Model.ID); err != nil || len(rows) != 0 {
		t.Fatalf("firm B should see 0 monitors, got %d (err=%v)", len(rows), err)
	}
}

func TestMovementActionsCheckTheRevisionAndFollowTheOneWayMachine(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	lc := w.newCase(pmCaseNumber, w.lawyer)
	id := pmEnableMust(t, w, lc, "fake")
	limiter, _ := pmLimiter()
	pmSweepMust(t, w, limiter)
	w.fake.Add(pmCNJDigits, pmMovement("m-1", 1_790_000_000, "Despacho"))
	pmMakeDue(t, w.ctx(), id)
	pmSweepMust(t, w, limiter)

	m := pmMonitorOfMovement(t, w.ctx(), id)
	act := func(h processmonitoring.Handling, rev int64) error {
		return processmonitoring.HandleMovement(w.ctx(), w.firmA.Model.ID, lc.ID, w.admin.User.ID, m.ID, rev, h)
	}
	assertMovementMachine(t, w, id, m, act)
}

func pmMonitorOfMovement(t *testing.T, ctx context.Context, monitorID int64) pmMonitorRef {
	t.Helper()
	m, err := db.SelectOne[pmMonitorRef](ctx, "SELECT id, revision FROM process_movements WHERE monitor_id = ?", monitorID)
	if err != nil {
		t.Fatal(err)
	}

	return m
}

func assertMovementMachine(t *testing.T, w pmWorld, id int64, m pmMonitorRef, act func(processmonitoring.Handling, int64) error) {
	t.Helper()
	mustErr(t, act(processmonitoring.HandlingRead, m.Revision+5), "stale revision")
	mustOK(t, act(processmonitoring.HandlingRead, m.Revision))
	mustErr(t, act(processmonitoring.HandlingRead, m.Revision+1), "already read")
	mustOK(t, act(processmonitoring.HandlingTriage, m.Revision+1))
	mustErr(t, act(processmonitoring.HandlingTriage, m.Revision+2), "terminal triada")
	if pmMovementCount(t, w.ctx(), id, "triada") != 1 {
		t.Fatal("expected 1 triada movement")
	}
	other := w.newCase(pmOtherCaseNumber, w.lawyer)
	mustErr(t, processmonitoring.HandleMovement(w.ctx(), w.firmA.Model.ID, other.ID, w.admin.User.ID, m.ID, m.Revision+2, processmonitoring.HandlingTriage), "wrong case")
}

func mustErr(t *testing.T, err error, label string) {
	t.Helper()
	if err == nil {
		t.Fatalf("expected error: %s", label)
	}
}

func mustOK(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func TestPagesLoadForManagersOnly(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	lc := w.newCase(pmCaseNumber, w.lawyer)
	w.as(w.admin).Get(pmIndexPath).AssertInertia("Erp/Law/Monitoramento/Index")
	tests.AssertForbidden(t, w.as(w.collaborator).Get(pmIndexPath))
	w.as(w.admin).Get(fmt.Sprintf("/erp/juridico/cases/%d", lc.ID)).AssertInertia("Erp/Law/Cases/Show")
}

func TestExportIncludesOnlyNonSealedCasesAndMemberRemovalCutsReferences(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	contact := w.firmA.Contact(func(c *models.Contact) { c.Name = "Maria Cliente" })
	openCase := newContactCase(w, contact.ID, "Caso aberto", pmCaseNumber)
	sealedCase := newContactCase(w, contact.ID, "Caso sigiloso", pmOtherCaseNumber)
	openID := pmEnableMust(t, w, openCase, "fake")
	pmEnableMust(t, w, sealedCase, "fake")
	w.fake.Add(pmCNJDigits, pmMovement("o-1", 1_790_000_000, "Andamento público"))
	w.fake.Add(pmOtherDigits, pmMovement("s-1", 1_790_000_000, pmSecretText))
	limiter, _ := pmLimiter()
	pmSweepMust(t, w, limiter)
	mustOK(t, legalcase.Seal(w.ctx(), &sealedCase, w.admin.User.ID))
	assertExportAndPseudonymize(t, w, contact.ID, openCase.ID, openID)
}

func newContactCase(w pmWorld, contactID int64, title, number string) models.LegalCase {
	return w.firmA.Case(func(c *models.LegalCase) {
		n := number
		c.Title, c.CaseNumber, c.ContactID = title, &n, &contactID
	})
}

func assertExportAndPseudonymize(t *testing.T, w pmWorld, contactID, openCaseID, openID int64) {
	t.Helper()
	exported, err := processmonitoring.ExportForContact(w.ctx(), w.firmA.Model.ID, contactID)
	if err != nil || len(exported) != 1 || exported[0].Description != "Andamento público" {
		t.Fatalf("unexpected export: %+v (err=%v)", exported, err)
	}
	m := pmMonitorOfMovement(t, w.ctx(), openID)
	if err := processmonitoring.HandleMovement(w.ctx(), w.firmA.Model.ID, openCaseID, w.admin.User.ID, m.ID, m.Revision, processmonitoring.HandlingTriage); err != nil {
		t.Fatal(err)
	}
	if err := processmonitoring.PseudonymizeMemberIn(w.ctx(), w.firmA.Model.ID, w.admin.User.ID); err != nil {
		t.Fatal(err)
	}
	left, _ := db.SelectOne[int64](w.ctx(), "SELECT count(*) FROM process_movements WHERE triaged_by_user_id IS NOT NULL OR read_by_user_id IS NOT NULL")
	creators, _ := db.SelectOne[int64](w.ctx(), "SELECT count(*) FROM process_monitors WHERE created_by_user_id IS NOT NULL")
	if left != 0 || creators != 0 {
		t.Fatalf("expected 0 user refs, got left=%d creators=%d", left, creators)
	}
}

func TestArchivingACaseForGoodErasesItsMonitorAndMovements(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	lc := w.newCase(pmCaseNumber, w.lawyer)
	id := pmEnableMust(t, w, lc, "fake")
	w.fake.Add(pmCNJDigits, pmMovement("m-1", 1_790_000_000, "Despacho"))
	limiter, _ := pmLimiter()
	pmSweepMust(t, w, limiter)

	today := date.Of(date.Now(w.ctx()))
	_, err := processmonitoring.PurgeCase(w.ctx(), today, &lc)
	mustOK(t, err)
	if pmMovementCount(t, w.ctx(), id, "lida") != 1 {
		t.Fatal("open case should not be purged")
	}
	assertArchivedCasePurged(t, w, today, &lc, id)
}

func assertArchivedCasePurged(t *testing.T, w pmWorld, today date.Date, lc *models.LegalCase, id int64) {
	t.Helper()
	closed := stallperiods.AddYears(today, -6)
	_, err := db.Exec(w.ctx(), "UPDATE legal_cases SET status = 'archived', closed_on = ? WHERE id = ?", closed, lc.ID)
	mustOK(t, err)
	_, err = processmonitoring.PurgeCase(w.ctx(), today, lc)
	mustOK(t, err)
	monitors, _ := db.SelectOne[int64](w.ctx(), "SELECT count(*) FROM process_monitors WHERE legal_case_id = ?", lc.ID)
	movements, _ := db.SelectOne[int64](w.ctx(), "SELECT count(*) FROM process_movements WHERE monitor_id = ?", id)
	if monitors != 0 || movements != 0 {
		t.Fatalf("expected 0 monitors/movements after purge, got %d/%d", monitors, movements)
	}
}

func TestKeyRotationRewrapsTheCNJAndTheMovementText(t *testing.T) {
	// Serial: rotation disables triggers (table locks) and would deadlock parallel tests.
	client, old, current := rotationClient(t, "aes-256-cbc")
	ctx := client.Context()
	firmID := insertID(t, ctx, "insert into firms (name, slug) values ('Firma PM', 'firma-pm')")
	caseID := insertID(t, ctx, "insert into legal_cases (firm_id, title, status, case_type) values (?, 'Caso', 'active', 'judicial')", firmID)
	monitorID := insertID(t, ctx, "insert into process_monitors (firm_id, legal_case_id, cnj_number_encrypted, tribunal, provider) values (?, ?, ?, '8.26', 'fake')", firmID, caseID, old.EncryptString(pmCNJDigits))
	digest := strings.Repeat("a", 64)
	if _, err := db.Exec(ctx, "insert into process_movements (firm_id, monitor_id, source, source_movement_id, occurred_at, description_encrypted, raw_sha256) values (?, ?, 'fake', 'old-1', now(), ?, ?)", firmID, monitorID, old.EncryptString(pmSecretText), digest); err != nil {
		t.Fatal(err)
	}
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()
	assertRotatedMonitorAndMovement(t, ctx, current, monitorID, digest)
}

func assertRotatedMonitorAndMovement(t *testing.T, ctx context.Context, current *crypt.Encrypter, monitorID int64, digest string) {
	t.Helper()
	rawCNJ, _ := db.SelectOne[string](ctx, "SELECT cnj_number_encrypted FROM process_monitors WHERE id = ?", monitorID)
	rawDesc, _ := db.SelectOne[string](ctx, "SELECT description_encrypted FROM process_movements WHERE monitor_id = ?", monitorID)
	gotCNJ, err := current.DecryptString(rawCNJ)
	if err != nil || gotCNJ != pmCNJDigits {
		t.Fatalf("rotated CNJ = %q (err=%v)", gotCNJ, err)
	}
	gotDesc, err := current.DecryptString(rawDesc)
	if err != nil || gotDesc != pmSecretText {
		t.Fatalf("rotated desc = %q (err=%v)", gotDesc, err)
	}
	kept, _ := db.SelectOne[string](ctx, "SELECT raw_sha256 FROM process_movements WHERE monitor_id = ?", monitorID)
	if kept != digest {
		t.Fatalf("digest changed: %q", kept)
	}
}

func TestLLMScannedPathsNeverTouchMovementsAndTheModuleHasNoLLMOrDataJudCode(t *testing.T) {
	t.Parallel()
	root := filepath.Join("..", "..")
	for _, rel := range []string{filepath.Join("services", "processmonitoring"), filepath.Join("support", "processmonitoringapi")} {
		checkDirLacksStrings(t, filepath.Join(root, rel), []string{"Gemini", "datajud", "api_publica", "siteassistant"})
	}
}

func checkDirLacksStrings(t *testing.T, dir string, forbidden []string) {
	t.Helper()
	entries, err := os.ReadDir(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, entry := range entries {
		data, err := os.ReadFile(filepath.Join(dir, entry.Name()))
		if err != nil {
			t.Fatal(err)
		}
		assertLacksAny(t, entry.Name(), string(data), forbidden)
	}
}

func assertLacksAny(t *testing.T, name, body string, forbidden []string) {
	t.Helper()
	for _, word := range forbidden {
		if strings.Contains(body, word) {
			t.Fatalf("%s mentions forbidden %q", name, word)
		}
	}
}

func TestTheStatusListKeepsEveryMonitorEvenPastFiveHundredCases(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	for i := range 505 {
		w.firmA.Case(func(c *models.LegalCase) { c.Title = fmt.Sprintf("Filler %d", i) })
	}
	monitored := w.newCase(pmCaseNumber, w.lawyer)
	id := pmEnableMust(t, w, monitored, "fake")

	views, err := processmonitoring.MonitorsVisibleTo(w.ctx(), w.admin.User.ID, w.firmA.Model.ID)
	if err != nil || len(views) != 1 || views[0].ID != id {
		t.Fatalf("unexpected views: %+v (err=%v)", views, err)
	}
	collabViews, err := processmonitoring.MonitorsVisibleTo(w.ctx(), w.collaborator.User.ID, w.firmA.Model.ID)
	if err != nil || len(collabViews) > 1 {
		t.Fatalf("unexpected collaborator views: %+v (err=%v)", collabViews, err)
	}
}
