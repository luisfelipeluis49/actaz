package tenancy

import (
	"testing"
	"time"
)

func TestAccessIsDueWhenNeverSetOrAWindowOld(t *testing.T) {
	now := time.Date(2026, 12, 11, 12, 0, 0, 0, time.UTC)
	ago := func(d time.Duration) *time.Time { at := now.Add(-d); return &at }

	for name, c := range accessCases(ago) {
		if got := AccessDue(c.last, now); got != c.due {
			t.Errorf("%s: AccessDue = %v, want %v", name, got, c.due)
		}
	}
}

type accessCase struct {
	last *time.Time
	due  bool
}

func accessCases(ago func(time.Duration) *time.Time) map[string]accessCase {
	return map[string]accessCase{
		"never":       {nil, true},
		"just now":    {ago(0), false},
		"14m59s":      {ago(14*time.Minute + 59*time.Second), false},
		"exactly 15m": {ago(15 * time.Minute), true},
		"an hour":     {ago(time.Hour), true},
		"clock skew":  {ago(-16 * time.Minute), true},
		"small skew":  {ago(-time.Minute), false},
	}
}

func TestNoFirmInContextIsFirmZero(t *testing.T) {
	if id := FirmID(t.Context()); id != 0 {
		t.Fatalf("FirmID without a member = %d, want 0 (matches no row)", id)
	}
}
