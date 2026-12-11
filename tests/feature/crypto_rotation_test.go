package feature_test

import (
	"context"
	"encoding/base64"
	"strings"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"

	"github.com/luisfelipeluis49/actaz/support/sealed"
	"github.com/luisfelipeluis49/actaz/tests"
)

// Throwaway keys for tests only.
var (
	currentKey  = "base64:" + base64.StdEncoding.EncodeToString([]byte("TEST-ONLY-rotation-current-key-0"))
	previousKey = "base64:" + base64.StdEncoding.EncodeToString([]byte("TEST-ONLY-rotation-previous-key0"))
)

const secretText = "Segredo de justiça ç ã — 123.456.789-09"

func rotationClient(t *testing.T, cipher string) (*laraveltest.Client, *crypt.Encrypter, *crypt.Encrypter) {
	t.Helper()
	client := tests.New(t, laraveltest.Env(map[string]string{
		"APP_KEY": currentKey, "APP_PREVIOUS_KEYS": previousKey, "APP_CIPHER": cipher,
	}))
	c, err := crypt.ParseCipher(cipher)
	if err != nil {
		t.Fatal(err)
	}
	old, err := crypt.New(previousKey, c)
	if err != nil {
		t.Fatal(err)
	}
	current, err := crypt.New(currentKey, c) // no previous key: opens only what rotation moved
	if err != nil {
		t.Fatal(err)
	}

	return client, old, current
}

func insertID(t *testing.T, ctx context.Context, query string, args ...any) int64 {
	t.Helper()
	id, err := db.SelectOne[int64](ctx, query+" returning id", args...)
	if err != nil {
		t.Fatal(err)
	}

	return id
}

type rotationSeed struct{ firm, contact, interaction, party, vault int64 }

// seed writes one row of each rotation mode, encrypted under the PREVIOUS key as a database would be after a key change.
func seed(t *testing.T, ctx context.Context, old *crypt.Encrypter) rotationSeed {
	t.Helper()
	var s rotationSeed
	s.firm = insertID(t, ctx, "insert into firms (name, slug) values ('Firma de teste', 'firma-de-teste')")
	s.contact = insertID(t, ctx, `insert into contacts (firm_id, contact_type, status, source, name, subject)
		values (?, 'lead', 'novo', 'manual', 'Contato', ?)`, s.firm, old.EncryptString(secretText))
	s.interaction = insertID(t, ctx, `insert into contact_interactions (firm_id, contact_id, kind, direction, occurred_at, summary)
		values (?, ?, 'ligacao', 'saida', now(), ?)`, s.firm, s.contact, old.EncryptString(secretText))
	s.party = seedParty(t, ctx, old, s)

	s.vault = seedVault(t, ctx, old, s.firm)

	return s
}

func seedParty(t *testing.T, ctx context.Context, old *crypt.Encrypter, s rotationSeed) int64 {
	t.Helper()
	stage, err := db.SelectOne[int64](ctx, "select id from funnel_stages where firm_id = ? and kind = 'open' order by position limit 1", s.firm)
	if err != nil {
		t.Fatal(err)
	}
	opp := insertID(t, ctx, "insert into opportunities (firm_id, contact_id, stage_id, title) values (?, ?, ?, 'Caso')", s.firm, s.contact, stage)
	oldIndex := sealed.Index(old.Keys()[0], sealed.LabelConflictDocument, s.firm, "12345678909")

	return insertID(t, ctx, `insert into opportunity_opposing_parties (firm_id, opportunity_id, name, name_key, document, document_index)
		values (?, ?, 'Parte', 'parte', ?, ?)`, s.firm, opp, old.EncryptString("12345678909"), oldIndex)
}

// seedVault stores a document whose data key is wrapped under the previous key, as Rust wrote it before a rotation.
func seedVault(t *testing.T, ctx context.Context, old *crypt.Encrypter, firm int64) int64 {
	t.Helper()
	dataKey, _ := sealed.NewDataKey()
	id := insertID(t, ctx, `insert into vault_documents (firm_id, title_encrypted, kind, disk, storage_path, data_key_encrypted, mime_type, size_bytes, sha256)
		values (?, 'x', 'other', 'vault', 'firms/1/documents/a.v1.enc', 'x', 'application/pdf', 1, repeat('a', 64))`, firm)
	title, err := sealed.SealFor(&dataKey, firm, id, sealed.PurposeTitle, []byte(secretText))
	if err != nil {
		t.Fatal(err)
	}
	wrapped, err := sealed.WrapDataKey(old.Keys(), firm, id, &dataKey)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := db.Exec(ctx, "update vault_documents set title_encrypted = ?, data_key_encrypted = ? where id = ?", sealed.EncodeEnvelope(title), wrapped, id); err != nil {
		t.Fatal(err)
	}

	return id
}

func TestRotationMovesEveryModeToTheCurrentKey(t *testing.T) {
	for _, cipher := range []string{"aes-256-cbc", "aes-256-gcm"} {
		t.Run(cipher, func(t *testing.T) {
			client, old, current := rotationClient(t, cipher)
			ctx := client.Context()
			s := seed(t, ctx, old)

			dry, err := sealed.Rotate(ctx, sealed.Options{DryRun: true})
			if err != nil || rewrittenCount(dry) < 4 {
				t.Fatalf("dry run: %v, counted %d", err, rewrittenCount(dry))
			}
			assertOnlyPrevious(t, ctx, current, s) // a dry run writes nothing
			rotateAndCheck(t, ctx, current, s)
		})
	}
}

func rotateAndCheck(t *testing.T, ctx context.Context, current *crypt.Encrypter, s rotationSeed) {
	t.Helper()
	if _, err := sealed.Rotate(ctx, sealed.Options{}); err != nil {
		t.Fatal(err)
	}
	assertMoved(t, ctx, current, s)
	assertVaultMoved(t, ctx, current, s)
	again, err := sealed.Rotate(ctx, sealed.Options{})
	if err != nil || rewrittenCount(again) != 0 {
		t.Errorf("a second run must rewrite nothing: %v, %d", err, rewrittenCount(again))
	}
	assertGuardsRestored(t, ctx)
}

func rewrittenCount(results []sealed.Result) (n int64) {
	for _, r := range results {
		n += r.Rewritten
	}

	return n
}

func stored(t *testing.T, ctx context.Context, column, table string, id int64) string {
	t.Helper()
	v, err := db.SelectOne[string](ctx, "select "+column+" from "+table+" where id = ?", id)
	if err != nil {
		t.Fatal(err)
	}

	return v
}

func assertOnlyPrevious(t *testing.T, ctx context.Context, current *crypt.Encrypter, s rotationSeed) {
	t.Helper()
	if _, err := current.DecryptString(stored(t, ctx, "subject", "contacts", s.contact)); err == nil {
		t.Error("a dry run must not rewrite")
	}
}

func assertMoved(t *testing.T, ctx context.Context, current *crypt.Encrypter, s rotationSeed) {
	t.Helper()
	for table, id := range map[string]int64{"contacts": s.contact} {
		got, err := current.DecryptString(stored(t, ctx, "subject", table, id))
		if err != nil || got != secretText {
			t.Errorf("%s: plaintext must survive rotation byte for byte (%v)", table, err)
		}
	}
	if got, err := current.DecryptString(stored(t, ctx, "summary", "contact_interactions", s.interaction)); err != nil || got != secretText {
		t.Errorf("append-only table: %v", err)
	}
	doc, err := current.DecryptString(stored(t, ctx, "document", "opportunity_opposing_parties", s.party))
	wantIndex := sealed.Index(current.Keys()[0], sealed.LabelConflictDocument, s.firm, "12345678909")
	if err != nil || doc != "12345678909" || !sealed.Equal(stored(t, ctx, "document_index", "opportunity_opposing_parties", s.party), wantIndex) {
		t.Errorf("blind index must be recomputed with the current key (%v)", err)
	}
}

func assertVaultMoved(t *testing.T, ctx context.Context, current *crypt.Encrypter, s rotationSeed) {
	t.Helper()
	key, previous, err := sealed.UnwrapDataKey(current.Keys(), s.firm, s.vault, stored(t, ctx, "data_key_encrypted", "vault_documents", s.vault))
	if err != nil || previous {
		t.Fatalf("the data key must open with the current key alone: %v", err)
	}
	title, err := sealed.DecodeEnvelope(stored(t, ctx, "title_encrypted", "vault_documents", s.vault))
	if err != nil {
		t.Fatal(err)
	}
	if got, err := sealed.OpenFor(&key, s.firm, s.vault, sealed.PurposeTitle, title); err != nil || string(got) != secretText {
		t.Errorf("the title stays under the data key and still opens: %v", err)
	}
}

// After rotation the append-only guard is enabled again and the setting is back to what it was.
func assertGuardsRestored(t *testing.T, ctx context.Context) {
	t.Helper()
	enabled, err := db.SelectOne[string](ctx, "select tgenabled::text from pg_trigger where tgname = 'contact_interactions_append_only'")
	if err != nil || enabled != "O" {
		t.Errorf("trigger state %q (%v)", enabled, err)
	}
	if _, err := db.Exec(ctx, "update contact_interactions set summary = summary"); err == nil || !strings.Contains(err.Error(), "append-only") {
		t.Errorf("the table must be append-only again: %v", err)
	}
}
