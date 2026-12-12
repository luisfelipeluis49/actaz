package deadlines_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"go.laravel.com/date"
)

// dt reads a YYYY-MM-DD test date.
func dt(s string) date.Date {
	value, err := date.Parse(s)
	if err != nil {
		panic(err)
	}

	return value
}

// court reads a J.TR court reference.
func court(s string) courtref.Ref {
	ref, ok := courtref.Parse(s)
	if !ok {
		panic("bad court " + s)
	}

	return ref
}

func procedural(kind deadlines.TriggerKind, trigger string, length int) deadlines.Request {
	return deadlines.Request{
		Kind:           deadlines.Procedural,
		TriggerKind:    kind,
		TriggerDate:    dt(trigger),
		Length:         length,
		Unit:           deadlines.BusinessDays,
		SoftOffsetDays: 2,
	}
}

func substantive(trigger string, length int, unit deadlines.LengthUnit) deadlines.Request {
	return deadlines.Request{
		Kind:           deadlines.Substantive,
		TriggerKind:    deadlines.Manual,
		TriggerDate:    dt(trigger),
		Length:         length,
		Unit:           unit,
		SoftOffsetDays: 2,
	}
}

func onCourt(req deadlines.Request, code string) deadlines.Request {
	req.Court = court(code)

	return req
}

func doubled(req deadlines.Request, reason deadlines.DoubledReason) deadlines.Request {
	req.DoubledReason = reason

	return req
}

func withOffset(req deadlines.Request, days int) deadlines.Request {
	req.SoftOffsetDays = days

	return req
}

// testCase is one hand-derived expectation: the derivation sits in a comment
// next to each row, never produced by running the engine.
type testCase struct {
	name  string
	basis string
	req   deadlines.Request
	fatal string
}

func assertCases(t *testing.T, cases []testCase, cal deadlines.Calendar) {
	t.Helper()
	for _, c := range cases {
		got, err := deadlines.Calculate(c.req, cal)
		if err != nil {
			t.Fatalf("%s [%s]: unexpected error %v", c.name, c.basis, err)
		}
		if got.FatalDate != dt(c.fatal) {
			t.Errorf("%s [%s]: fatal %s, want %s\ntrail: %+v", c.name, c.basis, got.FatalDate, c.fatal, got.Trail)
		}
		if got.SoftDate.After(got.FatalDate) {
			t.Errorf("%s: soft date must never be after the fatal date", c.name)
		}
		if got.RuleVersion != deadlines.RuleVersion {
			t.Errorf("%s: rule version %s", c.name, got.RuleVersion)
		}
	}
}

// calc computes a deadline that must succeed.
func calc(t *testing.T, req deadlines.Request, cal deadlines.Calendar) deadlines.Calculation {
	t.Helper()
	got, err := deadlines.Calculate(req, cal)
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}

	return got
}

// warningOf returns the warning with this code, failing the test if absent.
func warningOf(t *testing.T, c deadlines.Calculation, code string) deadlines.Warning {
	t.Helper()
	for _, w := range c.Warnings {
		if w.Code == code {
			return w
		}
	}
	t.Fatalf("warning %q missing in %+v", code, c.Warnings)

	return deadlines.Warning{}
}

func stepsOf(c deadlines.Calculation, kind deadlines.StepKind) []deadlines.Step {
	var steps []deadlines.Step
	for _, s := range c.Trail {
		if s.Kind == kind {
			steps = append(steps, s)
		}
	}

	return steps
}

func assertDate(t *testing.T, label string, got date.Date, want string) {
	t.Helper()
	if got != dt(want) {
		t.Errorf("%s = %s, want %s", label, got, want)
	}
}

func assertTrue(t *testing.T, label string, ok bool) {
	t.Helper()
	if !ok {
		t.Errorf("expected: %s", label)
	}
}
