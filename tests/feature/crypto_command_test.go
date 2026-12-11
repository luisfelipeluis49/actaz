package feature_test

import (
	"context"
	"testing"

	"go.laravel.com/db"
)

func TestSealedRotateKeysCommandRotatesAndReportsPendingColumns(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-gcm")
	s := seed(t, client.Context(), old)

	client.Command("sealed:rotate-keys --dry-run --batch 7").AssertSuccessful().
		AssertOutputContains("batch size: 7").AssertErrorOutputContains("would be re-encrypted")
	assertOnlyPrevious(t, client.Context(), current, s)

	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful().
		AssertOutputContains("batch size: 100").
		AssertErrorOutputContains("values re-encrypted").
		AssertErrorOutputContains("still depend on the service that owns them")
	assertMoved(t, client.Context(), current, s)
	assertVaultMoved(t, client.Context(), current, s)
}

func TestSealedRotateKeysFailsWhileAColumnIsPending(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	s := seed(t, client.Context(), old)

	client.Command("sealed:rotate-keys").AssertFailed().AssertErrorOutputContains("--allow-pending")
	assertMoved(t, client.Context(), current, s) // the rewrite itself still happened; only the exit status warns
}

func TestSealedRotateKeysOutputNeverCarriesAValue(t *testing.T) {
	client, old, _ := rotationClient(t, "aes-256-cbc")
	seed(t, client.Context(), old)

	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful().
		AssertOutputMissing(secretText).AssertErrorOutputMissing(secretText).
		AssertErrorOutputMissing("TEST-ONLY")
}

func TestDryRunLeavesTheAppendOnlyTriggerAlone(t *testing.T) {
	client, old, _ := rotationClient(t, "aes-256-cbc")
	ctx := client.Context()
	seed(t, ctx, old)
	before := triggerXmin(t, ctx)

	client.Command("sealed:rotate-keys --dry-run").AssertSuccessful()

	if after := triggerXmin(t, ctx); after != before {
		t.Errorf("a dry run touched the trigger row (xmin %s -> %s): it must not ALTER TABLE", before, after)
	}
	assertGuardsRestored(t, ctx)
}

// triggerXmin changes whenever ALTER TABLE .. DISABLE/ENABLE TRIGGER rewrites the pg_trigger row.
func triggerXmin(t *testing.T, ctx context.Context) string {
	t.Helper()
	x, err := db.SelectOne[string](ctx, "select xmin::text from pg_trigger where tgname = 'contact_interactions_append_only'")
	if err != nil {
		t.Fatal(err)
	}

	return x
}
