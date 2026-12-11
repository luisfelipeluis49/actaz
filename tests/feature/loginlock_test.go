package feature_test

import (
	"context"
	"fmt"
	"testing"
	"time"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/loginlock"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/tests"
	"go.laravel.com/model"
)

func TestTwentyFailuresFromManyAddressesSlowTheNextTryByTwoSeconds(t *testing.T) {
	client := tests.New(t)
	ctx := client.Context()

	for i := range loginlock.SlowdownThreshold {
		_, err := loginlock.Fail(ctx, "alvo@example.test", fmt.Sprintf("10.0.0.%d", i))
		fatal(t, err)
	}

	var waited []time.Duration

	fatal(t, loginlock.Slowdown(ctx, "alvo@example.test", func(_ context.Context, d time.Duration) { waited = append(waited, d) }))

	if len(waited) != 1 || waited[0] != 2*time.Second {
		t.Errorf("waited %v, want one 2s wait", waited)
	}
}

func TestFewerFailuresDoNotSlowTheTry(t *testing.T) {
	client := tests.New(t)
	_, err := loginlock.Fail(client.Context(), "alvo@example.test", "10.0.0.1")
	fatal(t, err)

	fatal(t, loginlock.Slowdown(client.Context(), "alvo@example.test", func(context.Context, time.Duration) {
		t.Error("slowed after a single failure")
	}))
}

func TestACountAfterTheLockExpiredRestartsAtOne(t *testing.T) {
	client := tests.New(t)
	ctx := client.Context()
	lockThePair(t, ctx)

	_, err := db.Exec(ctx, `UPDATE login_attempts SET locked_until = now() - interval '1 second' WHERE locked_until IS NOT NULL`)
	fatal(t, err)

	locked, err := loginlock.Fail(ctx, "alvo@example.test", "10.0.0.1")
	fatal(t, err)

	restarted, err := db.Table("login_attempts").Where("failed_attempts", "=", 1).Count(ctx)
	fatal(t, err)

	if locked || restarted != 1 {
		t.Errorf("locked=%v restarted rows=%d, want an unlocked pair restarted at 1", locked, restarted)
	}
}

// lockThePair fails the pair MaxFailures times so it is locked.
func lockThePair(t *testing.T, ctx context.Context) {
	t.Helper()

	for range loginlock.MaxFailures {
		_, err := loginlock.Fail(ctx, "alvo@example.test", "10.0.0.1")
		fatal(t, err)
	}
}

func TestNoFirmInTheContextMatchesNoRow(t *testing.T) {
	client := seeded(t)

	rows, err := model.Query[models.FirmUser]().Scope(tenancy.InCurrentFirm[models.FirmUser](client.Context())).Get(client.Context())
	fatal(t, err)

	if len(rows) != 0 {
		t.Errorf("%d memberships matched with no firm in the context", len(rows))
	}
}
