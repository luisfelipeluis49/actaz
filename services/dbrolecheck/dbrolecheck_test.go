package dbrolecheck_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/services/dbrolecheck"
)

func role(bits int) dbrolecheck.RoleAttributes {
	return dbrolecheck.RoleAttributes{
		Superuser: bits&1 != 0, BypassRLS: bits&2 != 0, CreateRole: bits&4 != 0, CreateDB: bits&8 != 0,
	}
}

func expected(r dbrolecheck.RoleAttributes) dbrolecheck.Verdict {
	switch {
	case r.Superuser:
		return dbrolecheck.Refuse
	case r.BypassRLS || r.CreateRole:
		return dbrolecheck.Warn
	default:
		return dbrolecheck.Ok
	}
}

func TestAllSixteenAttributeCombinationsHaveAVerdict(t *testing.T) {
	t.Parallel()

	for bits := range 16 {
		if got := dbrolecheck.Assess(role(bits)); got != expected(role(bits)) {
			t.Fatalf("bits %04b: %v", bits, got)
		}
	}
}

func TestNamedCases(t *testing.T) {
	t.Parallel()

	want := map[int]dbrolecheck.Verdict{
		0: dbrolecheck.Ok, 8: dbrolecheck.Ok, 2: dbrolecheck.Warn, 4: dbrolecheck.Warn,
		1: dbrolecheck.Refuse, 15: dbrolecheck.Refuse,
	}
	for bits, verdict := range want {
		if got := dbrolecheck.Assess(role(bits)); got != verdict {
			t.Fatalf("bits %d: %v", bits, got)
		}
	}
}

func TestOnlyServingCountsAsHTTP(t *testing.T) {
	t.Parallel()

	if !dbrolecheck.ServesHTTP(nil) || !dbrolecheck.ServesHTTP([]string{"serve"}) ||
		!dbrolecheck.ServesHTTP([]string{"--port", "80"}) {
		t.Fatal("serving shapes must count as HTTP")
	}

	for _, command := range []string{"migrate", "db:seed", "vault:sweep-orphans", "route:list"} {
		if dbrolecheck.ServesHTTP([]string{command, "--force"}) {
			t.Fatalf("%s must not count as HTTP", command)
		}
	}
}

func TestEnforcedOnlyInProductionWhileServing(t *testing.T) {
	t.Parallel()

	if !dbrolecheck.Enforced(true, []string{"serve"}) || dbrolecheck.Enforced(true, []string{"migrate"}) ||
		dbrolecheck.Enforced(false, []string{"serve"}) || dbrolecheck.Enforced(false, nil) {
		t.Fatal("enforcement rule wrong")
	}
}
