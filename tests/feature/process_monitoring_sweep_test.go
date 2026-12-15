package feature_test

import (
	"crypto/sha256"
	"encoding/hex"
	"net/http"
	"strings"
	"testing"
	"time"

	fw "go.laravel.com/config"
	"go.laravel.com/db"

	appconfig "github.com/luisfelipeluis49/actaz/config"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/processmonitoring"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
)

func TestEnablingSealsTheCNJAndIsAnAtomicUpsert(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	lc := w.newCase(pmCaseNumber, w.lawyer)
	id := pmEnableMust(t, w, lc, "fake")

	assertMonitorSealedAndUnique(t, w, lc, id)
	assertMonitorDeactivateAndReenable(t, w, lc, id)
}

func assertMonitorSealedAndUnique(t *testing.T, w pmWorld, lc models.LegalCase, id int64) {
	t.Helper()
	type storedRow struct {
		CNJ      string `db:"cnj_number_encrypted"`
		Tribunal string `db:"tribunal"`
	}
	stored, err := db.SelectOne[storedRow](w.ctx(), "SELECT cnj_number_encrypted, tribunal FROM process_monitors WHERE id = ?", id)
	if err != nil || strings.Contains(stored.CNJ, pmCNJDigits) || stored.Tribunal != "8.26" {
		t.Fatalf("unexpected stored monitor: %+v (err=%v)", stored, err)
	}
	if _, err := processmonitoring.Enable(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, &lc, "fake"); err == nil {
		t.Fatal("expected 409 on duplicate enable")
	}
	count, _ := db.SelectOne[int64](w.ctx(), "SELECT count(*) FROM process_monitors WHERE legal_case_id = ?", lc.ID)
	if count != 1 {
		t.Fatalf("monitor count = %d, want 1", count)
	}
}

func assertMonitorDeactivateAndReenable(t *testing.T, w pmWorld, lc models.LegalCase, id int64) {
	t.Helper()
	ref := pmMonitorOf(t, w.ctx(), lc.ID)
	if err := processmonitoring.Deactivate(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, id, ref.Revision+1); err == nil {
		t.Fatal("expected error on stale revision")
	}
	if err := processmonitoring.Deactivate(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, id, ref.Revision); err != nil {
		t.Fatal(err)
	}
	if err := processmonitoring.Deactivate(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, id, ref.Revision+1); err == nil {
		t.Fatal("expected error on already deactivated")
	}
	if again := pmEnableMust(t, w, lc, "fake"); again != id {
		t.Fatalf("re-enabled id = %d, want %d", again, id)
	}
}

func TestExtrajudicialAndUnnumberedCasesCannotBeMonitored(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	unnumbered := w.firmA.Case(func(c *models.LegalCase) { c.Title = "Sem número" })
	if _, err := processmonitoring.Enable(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, &unnumbered, "fake"); err == nil {
		t.Fatal("expected error for unnumbered case")
	}
	extrajudicial := w.firmA.Case(func(c *models.LegalCase) {
		c.Title = "Extrajudicial"
		c.CaseType = models.CaseTypeExtrajudicial
	})
	if _, err := processmonitoring.Enable(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, &extrajudicial, "fake"); err == nil {
		t.Fatal("expected error for extrajudicial case")
	}
}

func TestTheSweepUpsertsIdempotentlyAndNotifiesOnlyNewMovements(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	lc := w.newCase(pmCaseNumber, w.lawyer)
	id := pmEnableMust(t, w, lc, "fake")
	w.fake.Add(pmCNJDigits, pmMovement("m-1", 1_790_000_000, "Petição inicial distribuída"))
	limiter, _ := pmLimiter()

	report := pmSweepMust(t, w, limiter)
	if report.Checked != 1 || report.NewMovements != 1 || report.Notified != 0 || pmMovementCount(t, w.ctx(), id, "lida") != 1 {
		t.Fatalf("first sync unexpected: %+v", report)
	}
	if len(pmNotifications(t, w.ctx(), w.lawyer.User.ID)) != 0 {
		t.Fatal("first sync must not notify")
	}
	if pmSweepMust(t, w, limiter).Checked != 0 {
		t.Fatal("monitor checked within 20h should not be due")
	}
	assertSecondSweepNotifiesAndDeduplicates(t, w, lc.ID, id, limiter)
}

func assertSecondSweepNotifiesAndDeduplicates(t *testing.T, w pmWorld, caseID, id int64, limiter *processmonitoringapi.ProviderLimiter) {
	t.Helper()
	w.fake.Add(pmCNJDigits, pmMovement("m-2", 1_790_100_000, "Conclusos para despacho"))
	pmMakeDue(t, w.ctx(), id)
	report := pmSweepMust(t, w, limiter)
	if report.NewMovements != 1 || report.Notified != 2 || pmMovementCount(t, w.ctx(), id, "nova") != 1 {
		t.Fatalf("second sync unexpected: %+v", report)
	}
	sent := pmNotifications(t, w.ctx(), w.lawyer.User.ID)
	if len(sent) != 1 || strings.Contains(sent[0].Title+sent[0].Body, "cobrança") || strings.Contains(sent[0].Body, "Conclusos") {
		t.Fatalf("unexpected notification: %+v", sent)
	}
	pmMakeDue(t, w.ctx(), id)
	replay := pmSweepMust(t, w, limiter)
	deadlines, _ := db.SelectOne[int64](w.ctx(), "SELECT count(*) FROM deadlines WHERE legal_case_id = ?", caseID)
	if replay.Checked != 1 || replay.NewMovements != 0 || replay.Notified != 0 || deadlines != 0 {
		t.Fatalf("replay=%+v deadlines=%d", replay, deadlines)
	}
}

func TestTheProviderReceivesOnlyTheCNJNumberAndTheCourt(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	lc := w.newCase(pmCaseNumber, w.lawyer)
	pmEnableMust(t, w, lc, "fake")
	limiter, _ := pmLimiter()
	pmSweepMust(t, w, limiter)

	queries := w.fake.Queries()
	if len(queries) != 1 || queries[0].CNJDigits != pmCNJDigits || queries[0].Tribunal != "8.26" {
		t.Fatalf("unexpected queries: %+v", queries)
	}
}

func TestMovementTextIsSealedAtRest(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	id := pmEnableMust(t, w, w.newCase(pmCaseNumber, w.lawyer), "fake")
	w.fake.Add(pmCNJDigits, pmMovement("m-1", 1_790_000_000, pmSecretText))
	limiter, _ := pmLimiter()
	pmSweepMust(t, w, limiter)

	type row struct {
		Desc   string `db:"description_encrypted"`
		Digest string `db:"raw_sha256"`
	}
	got, err := db.SelectOne[row](w.ctx(), "SELECT description_encrypted, raw_sha256 FROM process_movements WHERE monitor_id = ?", id)
	sum := sha256.Sum256([]byte(pmSecretText))
	if err != nil || strings.Contains(got.Desc, "Fulano") || len(got.Digest) != 64 || got.Digest == hex.EncodeToString(sum[:]) {
		t.Fatalf("movement text or digest not sealed properly: %+v (err=%v)", got, err)
	}
}

func TestFailuresStoreACodeOnlyAndTheSweepContinues(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	a := pmEnableMust(t, w, w.newCase(pmCaseNumber, w.lawyer), "fake")
	b := pmEnableMust(t, w, w.newCase(pmOtherCaseNumber, w.lawyer), "fake")
	status := http.StatusServiceUnavailable
	w.fake.FailWith(&processmonitoringapi.SourceError{HTTPStatus: &status, Reason: processmonitoringapi.ReasonUnavailable})
	limiter, clock := pmLimiter()

	report := pmSweepMust(t, w, limiter)
	if report.Checked != 2 || report.Failed != 2 || report.RateLimited || len(clock.Sleeps()) != 1 {
		t.Fatalf("unexpected failure report: %+v, sleeps=%v", report, clock.Sleeps())
	}
	assertMonitorError(t, w, a, "unavailable", 1)
	assertMonitorError(t, w, b, "unavailable", 1)
	w.fake.FailWith(nil)
	pmMakeDue(t, w.ctx(), a)
	pmSweepMust(t, w, limiter)
	assertMonitorError(t, w, a, "", 0)
}

func assertMonitorError(t *testing.T, w pmWorld, id int64, wantErr string, wantFailures int32) {
	t.Helper()
	type errRow struct {
		LastError *string `db:"last_error"`
		Failures  int32   `db:"consecutive_failures"`
	}
	got, err := db.SelectOne[errRow](w.ctx(), "SELECT last_error, consecutive_failures FROM process_monitors WHERE id = ?", id)
	if err != nil {
		t.Fatal(err)
	}
	actualErr := ""
	if got.LastError != nil {
		actualErr = *got.LastError
	}
	if actualErr != wantErr || got.Failures != wantFailures {
		t.Fatalf("monitor %d: got (%q, %d), want (%q, %d)", id, actualErr, got.Failures, wantErr, wantFailures)
	}
}

func TestTheFirst429EndsTheRunAndPausesTheProvider(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	pmEnableMust(t, w, w.newCase(pmCaseNumber, w.lawyer), "fake")
	b := pmEnableMust(t, w, w.newCase(pmOtherCaseNumber, w.lawyer), "fake")
	status := http.StatusTooManyRequests
	w.fake.FailWith(&processmonitoringapi.SourceError{HTTPStatus: &status, Reason: processmonitoringapi.ReasonRateLimited})
	limiter, clock := pmLimiter()

	report := pmSweepMust(t, w, limiter)
	if !report.RateLimited || report.Checked != 1 || len(w.fake.Queries()) != 1 {
		t.Fatalf("unexpected 429 report: %+v", report)
	}
	never, _ := db.SelectOne[bool](w.ctx(), "SELECT last_checked_at IS NULL FROM process_monitors WHERE id = ?", b)
	_ = limiter.Acquire(w.ctx())
	sleeps := clock.Sleeps()
	if !never || len(sleeps) == 0 || sleeps[len(sleeps)-1] != 60*time.Second {
		t.Fatalf("never=%v sleeps=%v", never, sleeps)
	}
}

func TestInactiveMonitorsAndOtherProvidersAreSkipped(t *testing.T) {
	t.Parallel()
	w := newPMWorld(t)
	first := w.newCase(pmCaseNumber, w.lawyer)
	a := pmEnableMust(t, w, first, "fake")
	pmEnableMust(t, w, w.newCase(pmOtherCaseNumber, w.lawyer), "judit")
	ref := pmMonitorOf(t, w.ctx(), first.ID)
	if err := processmonitoring.Deactivate(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, a, ref.Revision); err != nil {
		t.Fatal(err)
	}
	limiter, _ := pmLimiter()
	report := pmSweepMust(t, w, limiter)
	if report.Checked != 0 || len(w.fake.Queries()) != 0 {
		t.Fatalf("expected 0 checked, got %+v", report)
	}
}

func TestWithoutAConfiguredKeyMonitoringIsDisabled(t *testing.T) {
	t.Parallel()
	cfg := appconfig.Load(fw.NewEnv(map[string]string{}))
	if cfg.ProcessMonitoring.IsConfigured() {
		t.Fatal("expected ProcessMonitoring.IsConfigured() == false without JUDIT_API_KEY")
	}
}
