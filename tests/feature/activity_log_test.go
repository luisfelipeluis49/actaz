package feature_test

import (
	"context"
	"encoding/json"
	"reflect"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/event"

	"github.com/luisfelipeluis49/actaz/events"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

func int64p(v int64) *int64 { return &v }

func newFirm(t *testing.T, ctx context.Context, slug string) int64 {
	t.Helper()

	return insertID(t, ctx, "insert into firms (name, slug) values (?, ?)", "Firma "+slug, slug)
}

func newActivityUser(t *testing.T, ctx context.Context, email string) int64 {
	t.Helper()

	return insertID(t, ctx, "insert into users (name, email, password) values ('Usuário', ?, 'x')", email)
}

func TestEventsWriteActivityRowsWithTheRustShape(t *testing.T) {
	ctx := tests.New(t).Context()
	firm := newFirm(t, ctx, "a")
	actor, target := newActivityUser(t, ctx, "a@example.test"), newActivityUser(t, ctx, "b@example.test")
	dispatchAll(t, ctx,
		events.UserLoggedIn{FirmID: &firm, UserID: actor, Email: "a@example.test"},
		events.UserProfileUpdated{FirmID: firm, ActorUserID: actor, TargetUserID: target, ProfileID: 2},
		events.ContactCreated{FirmID: firm, ActorUserID: int64p(actor), ContactID: 9, Source: "website_form"},
		events.ContactInteractionLogged{FirmID: firm, ContactID: 9, InteractionID: 11, Direction: "entrada"},
	)
	byAction := entriesByAction(t, ctx, firm, 4)
	assertEntry(t, byAction["contact.created"], "Contact", 9, `{"source":"website_form"}`)
	assertEntry(t, byAction["firm_user.profile_updated"], "User", target, `{"profile_id":2}`)
	assertEntry(t, byAction["contact.interaction_logged"], "ContactInteraction", 11,
		`{"contact_id":9,"corrects_interaction_id":null,"direction":"entrada"}`)
	assertEntry(t, byAction["auth.login"], "User", actor, `{"email":"a@example.test"}`)
}

func dispatchAll(t *testing.T, ctx context.Context, all ...any) {
	t.Helper()
	for _, e := range all {
		if err := event.Dispatch(ctx, e); err != nil {
			t.Fatal(err)
		}
	}
}

func entriesByAction(t *testing.T, ctx context.Context, firm int64, want int) map[string]models.ActivityLog {
	t.Helper()
	rows, err := models.ActivityForFirm(ctx, firm, 10)
	if err != nil || len(rows) != want {
		t.Fatalf("rows = %d, %v", len(rows), err)
	}
	byAction := map[string]models.ActivityLog{}
	for _, r := range rows {
		byAction[r.Action] = r
	}

	return byAction
}

func assertEntry(t *testing.T, row models.ActivityLog, subject string, id int64, metadata string) {
	t.Helper()
	got, _ := json.Marshal(row.Metadata.V)
	if row.SubjectType == nil || *row.SubjectType != subject || row.SubjectID == nil || *row.SubjectID != id || string(got) != metadata {
		t.Errorf("%s: subject %v/%v metadata %s", row.Action, row.SubjectType, row.SubjectID, got)
	}
	if row.CreatedAt.IsZero() || row.FirmID == nil || row.SubjectKey != nil {
		t.Errorf("%s: created_at %v firm %v subject_key %v", row.Action, row.CreatedAt, row.FirmID, row.SubjectKey)
	}
}

func TestActivityLogIsTenantScoped(t *testing.T) {
	ctx := tests.New(t).Context()
	a, b := newFirm(t, ctx, "a"), newFirm(t, ctx, "b")
	for _, firm := range []int64{a, a, b} {
		if err := event.Dispatch(ctx, events.ContactCreated{FirmID: firm, ContactID: 1, Source: "manual"}); err != nil {
			t.Fatal(err)
		}
	}
	rowsA, _ := models.ActivityForFirm(ctx, a, 10)
	rowsB, _ := models.ActivityForFirm(ctx, b, 10)
	if len(rowsA) != 2 || len(rowsB) != 1 || *rowsB[0].FirmID != b {
		t.Fatalf("firm A sees %d rows, firm B sees %d", len(rowsA), len(rowsB))
	}
}

func TestActivityMetadataRefusesSealedAndSecretKeys(t *testing.T) {
	ctx := tests.New(t).Context()
	for _, key := range []string{"password", "sealed_text", "token", "CPF", "case_number", "content", "access_token"} {
		_, err := models.RecordActivity(ctx, models.Activity{Action: "x.y", Metadata: map[string]any{key: secretText}})
		if err != models.ErrSensitiveMetadata {
			t.Errorf("%s: err = %v", key, err)
		}
	}
	if n, _ := db.SelectOne[int64](ctx, "select count(*) from activity_log where action = 'x.y'"); n != 0 {
		t.Errorf("a refused entry must not be written, found %d", n)
	}
}

var nestedSensitive = []any{
	map[string]any{"detail": map[string]any{"password": secretText}},
	map[string]any{"items": []any{map[string]any{"ok": 1}, map[string]any{"CPF": secretText}}},
	map[string]any{"a": []any{[]any{map[string]any{"sealed_text": secretText}}}},
	struct {
		Inner struct {
			Token string `json:"token"`
		} `json:"inner"`
	}{},
}

func TestActivityMetadataRefusesSensitiveKeysNestedAnywhere(t *testing.T) {
	ctx := tests.New(t).Context()
	for i, metadata := range nestedSensitive {
		if _, err := models.RecordActivity(ctx, models.Activity{Action: "x.nested", Metadata: metadata}); err != models.ErrSensitiveMetadata {
			t.Errorf("case %d: err = %v", i, err)
		}
	}
	if n, _ := db.SelectOne[int64](ctx, "select count(*) from activity_log where action = 'x.nested'"); n != 0 {
		t.Errorf("a refused entry must not be written, found %d", n)
	}
}

// Keys the Rust app really logs (grep of record_activity at rust-final) must keep working: a listener that returns an
// error stops the event, so a too eager filter would fail requests after the port.
func TestActivityMetadataAcceptsTheKeysRustLogs(t *testing.T) {
	ctx := tests.New(t).Context()
	keys := []string{"vault_document_id", "document_kind", "document_count", "document_id", "credentials_deleted", "monthly_token_budget", "export_kind", "profile_id"}
	for _, key := range keys {
		if _, err := models.RecordActivity(ctx, models.Activity{Action: "x.ok", Metadata: map[string]any{key: 1}}); err != nil {
			t.Errorf("%s: %v", key, err)
		}
	}
}

// By construction: the only text an event may carry is an email, an enumerated source or a direction. A new string field
// on an event needs a decision here, which is where a reviewer would catch a sealed value on its way to the log.
func TestEventsCarryNoFreeText(t *testing.T) {
	allowed := map[string]bool{"UserLoggedIn.Email": true, "ContactCreated.Source": true, "ContactInteractionLogged.Direction": true}
	for _, e := range []any{events.UserLoggedIn{}, events.UserProfileUpdated{}, events.ContactCreated{}, events.ContactInteractionLogged{}} {
		typ := reflect.TypeOf(e)
		for i := range typ.NumField() {
			f := typ.Field(i)
			if f.Type.Kind() == reflect.String && !allowed[typ.Name()+"."+f.Name] {
				t.Errorf("%s.%s is free text: log identifiers instead", typ.Name(), f.Name)
			}
		}
	}
}

func TestActivityLogHoldsNoSealedPlaintextAfterRotationAndEvents(t *testing.T) {
	client, old, _ := rotationClient(t, "aes-256-gcm")
	ctx := client.Context()
	s := seed(t, ctx, old)
	_ = event.Dispatch(ctx, events.ContactCreated{FirmID: s.firm, ContactID: s.contact, Source: "manual"})
	_ = event.Dispatch(ctx, events.ContactInteractionLogged{FirmID: s.firm, ContactID: s.contact, InteractionID: s.interaction, Direction: "saida"})
	client.Command("sealed:rotate-keys --allow-pending").AssertSuccessful()

	all, err := db.SelectOne[string](ctx, "select coalesce(string_agg(metadata::text || action || coalesce(subject_type, ''), ' '), '') from activity_log")
	if err != nil {
		t.Fatal(err)
	}
	for _, needle := range []string{secretText, "12345678909", "123.456.789-09", currentKey, previousKey} {
		if contains(all, needle) {
			t.Errorf("the activity log must never hold %q", needle[:6])
		}
	}
}

func contains(haystack, needle string) bool {
	return len(needle) > 0 && strings.Contains(haystack, needle)
}
