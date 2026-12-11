package feature_test

import (
	"context"
	"regexp"
	"strings"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/crypto"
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
	for _, c := range crypto.Columns {
		if registered[c.Key()] {
			t.Errorf("%s is registered twice", c.Key())
		}
		registered[c.Key()] = true
	}
	for key := range schemaColumns(t, ctx, `column_name like '%\_encrypted'`) {
		_, excluded := crypto.Excluded[key]
		if !registered[key] && !excluded {
			t.Errorf("%s is not in crypto.Columns or crypto.Excluded", key)
		}
	}
}

func TestEveryRegisteredColumnExistsAndIsRotatableById(t *testing.T) {
	ctx := tests.New(t).Context()
	all := schemaColumns(t, ctx, "true")
	for _, c := range crypto.Columns {
		if !identifier.MatchString(c.Table) || !identifier.MatchString(c.Column) {
			t.Fatalf("%s: identifiers must be plain snake_case", c.Key())
		}
		hasID := all[c.Table+".id"] || c.Mode == crypto.ModeService // service-rotated tables may use a composite key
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
	for _, c := range crypto.Columns {
		if c.Mode == crypto.ModeService {
			continue
		}
		if msg := guardProblem(c, updateTriggers(t, ctx, c.Table)); msg != "" {
			t.Errorf("%s: %s", c.Key(), msg)
		}
	}
}

func guardProblem(c crypto.Column, triggers []triggerInfo) string {
	switch {
	case c.Mode == crypto.ModeDirect && len(triggers) > 0:
		return "ModeDirect, but " + triggers[0].Name + " guards UPDATE"
	case c.Mode == crypto.ModeTrigger && !anyNamed(triggers, c.Guard):
		return "no UPDATE trigger named " + c.Guard
	case (c.Mode == crypto.ModeSetting || c.Mode == crypto.ModeWrappedKey) && c.Guard != "" && !anySource(triggers, c.Guard):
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
