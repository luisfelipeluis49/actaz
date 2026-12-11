package feature_test

import (
	"context"
	"os"
	"regexp"
	"slices"
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/sealed"
	"github.com/luisfelipeluis49/actaz/tests"
)

var identifier = regexp.MustCompile(`^[a-z][a-z0-9_]*$`)

type columnName struct {
	Table  string `db:"table_name"`
	Column string `db:"column_name"`
}

func schemaColumns(t *testing.T, ctx context.Context, where string) map[string]bool {
	t.Helper()
	rows, err := db.Select[columnName](ctx, "select table_name, column_name from information_schema.columns where table_schema = 'public' and "+where)
	if err != nil {
		t.Fatal(err)
	}
	found := map[string]bool{}
	for _, r := range rows {
		found[r.Table+"."+r.Column] = true
	}

	return found
}

// Every encrypted column must be rotated by sealed:rotate-keys (AGENTS.md section 10). A column added by a migration
// and forgotten here fails this test.
func TestEveryEncryptedColumnIsInTheRegistry(t *testing.T) {
	ctx := tests.New(t).Context()
	registered := map[string]bool{}
	for _, c := range sealed.Columns {
		if registered[c.Key()] {
			t.Errorf("%s is registered twice", c.Key())
		}
		registered[c.Key()] = true
	}
	for key := range schemaColumns(t, ctx, `column_name like '%\_encrypted'`) {
		_, excluded := sealed.Excluded[key]
		if !registered[key] && !excluded {
			t.Errorf("%s is not in sealed.Columns or sealed.Excluded", key)
		}
	}
}

func TestEveryRegisteredColumnExistsAndIsRotatableById(t *testing.T) {
	ctx := tests.New(t).Context()
	all := schemaColumns(t, ctx, "true")
	for _, c := range sealed.Columns {
		if !identifier.MatchString(c.Table) || !identifier.MatchString(c.Column) {
			t.Fatalf("%s: identifiers must be plain snake_case", c.Key())
		}
		hasID := all[c.Table+".id"] || c.Mode == sealed.ModeService // service-rotated tables may use a composite key
		if !all[c.Key()] || !hasID {
			t.Errorf("%s: the column or the table's id does not exist", c.Key())
		}
		if c.Index != nil && !all[c.Table+"."+c.Index.Column] {
			t.Errorf("%s: the index column %s does not exist", c.Key(), c.Index.Column)
		}
	}
}

type triggerInfo struct {
	Name   string `db:"tgname"`
	Source string `db:"prosrc"`
}

func updateTriggers(t *testing.T, ctx context.Context, table string) []triggerInfo {
	t.Helper()
	rows, err := db.Select[triggerInfo](ctx, `select t.tgname, p.prosrc from pg_trigger t
		join pg_class c on c.oid = t.tgrelid join pg_proc p on p.oid = t.tgfoid
		where not t.tgisinternal and (t.tgtype & 16) <> 0 and c.relname = ?`, table)
	if err != nil {
		t.Fatal(err)
	}

	return rows
}

// The registry's rotation mode must match what the database enforces, or sealed:rotate-keys fails in production.
func TestRotationModesMatchTheDatabaseTriggers(t *testing.T) {
	ctx := tests.New(t).Context()
	for _, c := range sealed.Columns {
		if c.Mode == sealed.ModeService {
			continue
		}
		if msg := guardProblem(c, updateTriggers(t, ctx, c.Table)); msg != "" {
			t.Errorf("%s: %s", c.Key(), msg)
		}
	}
}

func guardProblem(c sealed.Column, triggers []triggerInfo) string {
	switch {
	case c.Mode == sealed.ModeDirect && len(triggers) > 0:
		return "ModeDirect, but " + triggers[0].Name + " guards UPDATE"
	case c.Mode == sealed.ModeTrigger && !anyNamed(triggers, c.Guard):
		return "no UPDATE trigger named " + c.Guard
	case (c.Mode == sealed.ModeSetting || c.Mode == sealed.ModeWrappedKey) && c.Guard != "" && !anySource(triggers, c.Guard):
		return "no UPDATE trigger honours " + c.Guard
	}

	return ""
}

func anySource(triggers []triggerInfo, setting string) bool {
	for _, tr := range triggers {
		if strings.Contains(tr.Source, setting) {
			return true
		}
	}

	return false
}

func anyNamed(triggers []triggerInfo, name string) bool {
	for _, tr := range triggers {
		if tr.Name == name {
			return true
		}
	}

	return false
}

// Encrypted columns whose names do not end in `_encrypted`, from the Rust inventory (the `Encrypted<` fields of
// src/models and the UPDATE statements of sealed:rotate-keys and the service rotate functions at tag rust-final). The
// naming test cannot find these, so this list pins them; a Rust column missing here is a column the command would skip.
var plainNamedEncrypted = []string{
	"contacts.subject", "contacts.description", "contact_consents.ip_address", "contact_consents.user_agent",
	"contact_interactions.summary", "legal_cases.sealed_text", "legal_cases.secrecy_lift_decision",
	"court_credentials.login", "court_credentials.password", "court_credentials.notes", "proposals.terms",
	"proposals.issuance", "proposal_templates.defaults", "opportunity_opposing_parties.document",
	"conflict_clearances.justification", "crm_conflict_records.subject_name", "crm_conflict_records.opposing_party_names",
	"crm_conflict_records.subject_document", "crm_conflict_records.opposing_parties", "publications.sealed_content",
	"publication_revisions.sealed_payload", "time_entries.description", "domicilio_representatives.cpf",
	"domicilio_credentials.secret", "domicilio_communications.source_process", "domicilio_communications.content",
	"domicilio_openings.cpf", "finance_entries.description", "finance_titles.description", "invoices.service_description",
	"invoice_items.description", "invoice_items.member_name_snapshot",
}

func TestEncryptedColumnsWithoutTheSuffixAreRegistered(t *testing.T) {
	registered := map[string]bool{}
	for _, c := range sealed.Columns {
		registered[c.Key()] = true
	}
	for _, key := range plainNamedEncrypted {
		if !registered[key] {
			t.Errorf("%s is encrypted in Rust but missing from sealed.Columns", key)
		}
	}
}

// rawSQLEncrypted are the plain-named registry columns with no typed `Encrypted<` struct field in Rust: they are
// written through raw SQL (invoicing, sealed_keys), as a JSON document (`proposals.*`, `proposal_templates.defaults`)
// or embedded in JSON (`crm_conflict_records.opposing_parties`). Each was found in an UPDATE of sealed:rotate-keys or a
// service rotate function.
var rawSQLEncrypted = map[string]bool{
	"proposals.terms": true, "proposals.issuance": true, "proposal_templates.defaults": true,
	"crm_conflict_records.opposing_parties": true, "invoices.service_description": true, "invoice_items.member_name_snapshot": true,
}

// V2: every registry column without the `_encrypted` suffix is a field Rust types as Encrypted<..> (the committed
// list is `scripts/migration/rust-encrypted-fields.py` run at rust-final), or one of the documented raw-SQL columns.
func TestPlainNamedRegistryColumnsMatchTheRustEncryptedFields(t *testing.T) {
	fields := rustEncryptedFields(t)
	for _, c := range sealed.Columns {
		if strings.HasSuffix(c.Column, "_encrypted") {
			continue
		}
		switch {
		case rawSQLEncrypted[c.Key()]:
		case fields[c.Column] || fields[c.Column+"_encrypted"]:
		default:
			t.Errorf("%s has no Encrypted<..> field in Rust and is not a documented raw-SQL column", c.Key())
		}
	}
	for key := range rawSQLEncrypted {
		if !slices.ContainsFunc(sealed.Columns, func(c sealed.Column) bool { return c.Key() == key }) {
			t.Errorf("%s is listed as raw SQL but is not registered", key)
		}
	}
}

func rustEncryptedFields(t *testing.T) map[string]bool {
	t.Helper()
	raw, err := os.ReadFile("../../support/sealed/testdata/rust_encrypted_fields.txt")
	if err != nil {
		t.Fatal(err)
	}
	fields := map[string]bool{}
	for _, name := range strings.Fields(string(raw)) {
		fields[name] = true
	}

	return fields
}
