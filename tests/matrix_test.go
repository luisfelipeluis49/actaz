package tests

import (
	"fmt"
	"testing"
)

// stopT is a TB whose Fatalf stops with its message.
type stopT struct {
	testing.TB
}

type fatal string

func (stopT) Helper() {}

func (stopT) Fatalf(format string, args ...any) { panic(fatal(fmt.Sprintf(format, args...))) }

func TestAnUnknownMethodFailsTheRow(t *testing.T) {
	defer func() {
		got, ok := recover().(fatal)
		if !ok || got == "" {
			t.Errorf("an unknown method must stop the row with a message, got %v", got)
		}
	}()

	send(stopT{}, nil, Endpoint{Name: "typo", Method: "GTE"}, Target{})
}
