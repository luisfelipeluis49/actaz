package feature_test

import (
	"context"
	"sync"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/processmonitoring"
	"github.com/luisfelipeluis49/actaz/support/processmonitoringapi"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	pmCaseNumber      = "1000123-35.2024.8.26.0100"
	pmCNJDigits       = "10001233520248260100"
	pmOtherCaseNumber = "0001234-32.2023.5.02.0001"
	pmOtherDigits     = "00012343220235020001"
	pmSecretText      = "Despacho sigiloso sobre Fulano de Tal"
	pmIndexPath       = "/erp/juridico/monitoramento"
)

type pmWorld struct {
	t            testing.TB
	firmA, firmB *tests.Firm
	admin        *tests.Member
	lawyer       *tests.Member
	collaborator *tests.Member
	adminB       *tests.Member
	fake         *processmonitoringapi.FakeSource
}

func newPMWorld(t testing.TB) pmWorld {
	t.Helper()
	firmA, firmB := tests.TwoFirms(t)
	fake := processmonitoringapi.NewFakeSource()
	services.From(firmA.Client.Context()).ProcessDataSource = fake

	return pmWorld{
		t: t, firmA: firmA, firmB: firmB,
		admin: firmA.Admin(), lawyer: firmA.Lawyer(), collaborator: firmA.Staff(),
		adminB: firmB.Admin(), fake: fake,
	}
}

func (w pmWorld) ctx() context.Context { return w.firmA.Client.Context() }

func (w pmWorld) as(m *tests.Member) *laraveltest.Client { return w.firmA.Client.ActingAs(&m.User) }

func (w pmWorld) newCase(number string, responsible *tests.Member) models.LegalCase {
	num := number
	return w.firmA.Case(func(c *models.LegalCase) {
		c.Title = "Ação de cobrança"
		c.CaseNumber = &num
		if responsible != nil {
			c.ResponsibleUserID = &responsible.User.ID
		}
	})
}

func pmMovement(id string, unix int64, text string) processmonitoringapi.RawMovement {
	code := "Juntada"
	return processmonitoringapi.RawMovement{
		SourceMovementID: id, OccurredUnix: unix, Code: &code, Description: text,
	}
}

type pmFakeClock struct {
	mu     sync.Mutex
	now    time.Duration
	sleeps []time.Duration
}

func (c *pmFakeClock) Now() time.Duration {
	c.mu.Lock()
	defer c.mu.Unlock()
	return c.now
}

func (c *pmFakeClock) Sleep(_ context.Context, d time.Duration) error {
	c.mu.Lock()
	defer c.mu.Unlock()
	c.sleeps = append(c.sleeps, d)
	c.now += d
	return nil
}

func (c *pmFakeClock) Sleeps() []time.Duration {
	c.mu.Lock()
	defer c.mu.Unlock()
	out := make([]time.Duration, len(c.sleeps))
	copy(out, c.sleeps)
	return out
}

func pmLimiter() (*processmonitoringapi.ProviderLimiter, *pmFakeClock) {
	clock := &pmFakeClock{}
	return processmonitoringapi.NewProviderLimiter(clock, processmonitoringapi.Spacing), clock
}

type pmMonitorRef struct {
	ID       int64 `db:"id"`
	Revision int64 `db:"revision"`
}

func pmMonitorOf(t testing.TB, ctx context.Context, caseID int64) pmMonitorRef {
	t.Helper()
	ref, err := db.SelectOne[pmMonitorRef](ctx, "SELECT id, revision FROM process_monitors WHERE legal_case_id = ?", caseID)
	if err != nil {
		t.Fatal(err)
	}

	return ref
}

func pmMakeDue(t testing.TB, ctx context.Context, monitorID int64) {
	t.Helper()
	if _, err := db.Exec(ctx, "UPDATE process_monitors SET last_checked_at = now() - interval '30 hours' WHERE id = ?", monitorID); err != nil {
		t.Fatal(err)
	}
}

func pmMovementCount(t testing.TB, ctx context.Context, monitorID int64, status string) int64 {
	t.Helper()
	n, err := db.SelectOne[int64](ctx, "SELECT count(*) FROM process_movements WHERE monitor_id = ? AND status = ?", monitorID, status)
	if err != nil {
		t.Fatal(err)
	}

	return n
}

type pmNotifRow struct {
	Title string `db:"title"`
	Body  string `db:"body"`
}

func pmNotifications(t testing.TB, ctx context.Context, userID int64) []pmNotifRow {
	t.Helper()
	rows, err := db.Select[pmNotifRow](ctx, "SELECT title, body FROM in_app_notifications WHERE user_id = ? AND kind = 'processo.andamento'", userID)
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

func pmEnableMust(t testing.TB, w pmWorld, lc models.LegalCase, provider string) int64 {
	t.Helper()
	id, err := processmonitoring.Enable(w.ctx(), w.firmA.Model.ID, w.admin.User.ID, &lc, provider)
	if err != nil {
		t.Fatalf("Enable failed: %v", err)
	}

	return id
}

func pmSweepMust(t testing.TB, w pmWorld, limiter *processmonitoringapi.ProviderLimiter) processmonitoring.SweepReport {
	t.Helper()
	report, err := processmonitoring.Sweep(w.ctx(), w.fake, limiter)
	if err != nil {
		t.Fatalf("Sweep failed: %v", err)
	}

	return report
}
