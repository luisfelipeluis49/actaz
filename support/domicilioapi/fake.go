package domicilioapi

import (
	"context"
	"sync"

	"github.com/luisfelipeluis49/actaz/models"
)

// FakeCallKind identifies a recorded portal operation on FakeAPI.
type FakeCallKind string

const (
	CallList   FakeCallKind = "list"
	CallOpen   FakeCallKind = "open"
	CallWhoami FakeCallKind = "whoami"
)

// FakeCall captures a call made against FakeAPI.
type FakeCall struct {
	Kind          FakeCallKind
	From          string
	To            string
	Process       string
	Communication string
	OnBehalfOf    string
}

// FakeAPI is an in-memory Domicílio API implementation for tests.
type FakeAPI struct {
	mu            sync.Mutex
	items         []map[string]any
	calls         []FakeCall
	failStatus    *int
	alreadyOpened bool
}

// NewFakeAPI returns an initialized FakeAPI.
func NewFakeAPI() *FakeAPI { return &FakeAPI{} }

// SetItems replaces the listed items in raw portal JSON format.
func (f *FakeAPI) SetItems(items []map[string]any) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.items = items
}

// FailWith configures subsequent API calls to fail with status (0 = network failure).
func (f *FakeAPI) FailWith(status int) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.failStatus = &status
}

// ClearFailure stops injecting failures.
func (f *FakeAPI) ClearFailure() {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.failStatus = nil
}

// AnswerAlreadyOpened causes subsequent Open calls to return AlreadyOpened.
func (f *FakeAPI) AnswerAlreadyOpened() {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.alreadyOpened = true
}

// Calls returns a copy of all calls recorded so far.
func (f *FakeAPI) Calls() []FakeCall {
	f.mu.Lock()
	defer f.mu.Unlock()

	return append([]FakeCall(nil), f.calls...)
}

// Openings counts recorded Abrir Teor calls.
func (f *FakeAPI) Openings() int {
	n := 0
	for _, c := range f.Calls() {
		if c.Kind == CallOpen {
			n++
		}
	}

	return n
}

func (f *FakeAPI) failure(op string) error {
	if f.failStatus == nil {
		return nil
	}
	var status *int
	if *f.failStatus != 0 {
		s := *f.failStatus
		status = &s
	}

	return apiErr(op, status, "fake failure")
}

// List implements API.
func (f *FakeAPI) List(_ context.Context, auth *APIAuth, q ListQuery) ([]ListedCommunication, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.calls = append(f.calls, FakeCall{Kind: CallList, From: q.From.String(), To: q.To.String(), OnBehalfOf: auth.OnBehalfOf})
	if err := f.failure("list"); err != nil {
		return nil, err
	}

	return f.filterItems(q), nil
}

func (f *FakeAPI) filterItems(q ListQuery) []ListedCommunication {
	var out []ListedCommunication
	for _, raw := range f.items {
		parsed, ok := ParseItem(raw)
		if ok && !parsed.Sent.Literal.Before(q.From) && !parsed.Sent.Literal.After(q.To) {
			out = append(out, parsed)
		}
	}

	return out
}

// Open implements API.
func (f *FakeAPI) Open(_ context.Context, auth *APIAuth, process, comm string) (OpenResult, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.calls = append(f.calls, FakeCall{Kind: CallOpen, Process: process, Communication: comm, OnBehalfOf: auth.OnBehalfOf})
	if err := f.failure("open"); err != nil {
		return OpenResult{}, err
	}
	if f.alreadyOpened {
		return OpenResult{AlreadyOpened: true}, nil
	}
	c := models.CommunicationContent{
		Links: []string{"https://tribunal.invalid/teor/" + comm}, AdditionalLinks: []string{},
	}

	return OpenResult{Content: &c}, nil
}

// Whoami implements API.
func (f *FakeAPI) Whoami(_ context.Context, auth *APIAuth) (string, error) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.calls = append(f.calls, FakeCall{Kind: CallWhoami, OnBehalfOf: auth.OnBehalfOf})
	if err := f.failure("whoami"); err != nil {
		return "", err
	}

	return "3fa85f64-5717-4562-b3fc-2c963f66afa6", nil
}
