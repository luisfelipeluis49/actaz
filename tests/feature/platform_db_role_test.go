package feature_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/services/dbrolecheck"
	"github.com/luisfelipeluis49/actaz/tests"
)

func TestTheTestDatabaseRoleQueryReturnsARowThatFeedsTheDecision(t *testing.T) {
	ctx := tests.New(t).Context()

	role, found, err := dbrolecheck.CurrentRole(ctx)
	if err != nil || !found {
		t.Fatalf("pg_roles has a row for current_user: found=%v err=%v", found, err)
	}

	verdict := dbrolecheck.Assess(role)
	if (verdict == dbrolecheck.Refuse) != role.Superuser {
		t.Fatalf("verdict %v for superuser=%v", verdict, role.Superuser)
	}

	outcome, err := dbrolecheck.Run(ctx, true, []string{"serve"})
	if err != nil || outcome.Skipped || outcome.Unverified || outcome.Verdict != verdict {
		t.Fatalf("outcome %+v err %v", outcome, err)
	}
}

func TestNothingIsEnforcedForLocalTestingOrConsoleCommands(t *testing.T) {
	ctx := tests.New(t).Context()

	outcome, err := dbrolecheck.Run(ctx, false, []string{"serve"})
	if err != nil || !outcome.Skipped {
		t.Fatalf("non-production: %+v %v", outcome, err)
	}

	for _, command := range []string{"migrate", "db:seed", "vault:sweep-orphans"} {
		outcome, err = dbrolecheck.Run(ctx, true, []string{command})
		if err != nil || !outcome.Skipped {
			t.Fatalf("%s: %+v %v", command, outcome, err)
		}
	}
}
