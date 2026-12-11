package feature_test

import (
	"context"
	"testing"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// Tables whose immutability trigger accepts the UPDATE only while a transaction-local setting is on. The trigger tests
// check the setting's name; these rows check the UPDATE really passes, on the real triggers.
type guarded struct{ conflict, title, entry int64 }

func seedGuarded(t *testing.T, ctx context.Context, old *crypt.Encrypter, firm int64) guarded {
	t.Helper()
	member := newMember(t, ctx, firm)
	var g guarded
	g.conflict = seedConflict(t, ctx, old, firm)
	category, err := db.SelectOne[int64](ctx, "select id from finance_categories where firm_id = ? and nature = 'receita' and active order by id limit 1", firm)
	if err != nil {
		t.Fatal(err)
	}
	g.title, g.entry = seedFinance(t, ctx, old, firm, category, member)

	return g
}

func seedConflict(t *testing.T, ctx context.Context, old *crypt.Encrypter, firm int64) int64 {
	t.Helper()

	return insertID(t, ctx, `insert into crm_conflict_records (firm_id, kind, subject_name, opposing_parties, opposing_party_names, triage_date, erased_on, purge_on, subject_document, subject_document_index)
		values (?, 'ex_lead', ?, '[]'::jsonb, ?, current_date, current_date, current_date + 30, ?, ?)`,
		firm, old.EncryptString(secretText), old.EncryptString("Parte"), old.EncryptString("98765432100"),
		sealed.Index(old.Keys()[0], sealed.LabelConflictDocument, firm, "98765432100"))
}

func seedFinance(t *testing.T, ctx context.Context, old *crypt.Encrypter, firm, category, member int64) (title, entry int64) {
	t.Helper()
	title = insertID(t, ctx, `insert into finance_titles (firm_id, kind, category_id, description, issued_on, due_on, competence_month, amount_cents, created_by)
		values (?, 'receber', ?, ?, current_date, current_date, date_trunc('month', current_date)::date, 100, ?)`,
		firm, category, old.EncryptString(secretText), member)
	account := insertID(t, ctx, "insert into finance_accounts (firm_id, kind, name, opened_on) values (?, 'caixa', 'Caixa', current_date)", firm)
	entry = insertID(t, ctx, `insert into finance_entries (firm_id, account_id, category_id, amount_cents, direction, occurred_on, competence_month, description, created_by)
		values (?, ?, ?, 100, 'entrada', current_date, date_trunc('month', current_date)::date, ?, ?)`,
		firm, account, category, old.EncryptString(secretText), member)

	return title, entry
}

// newMember returns a firm_user id, the author the finance tables point at.
func newMember(t *testing.T, ctx context.Context, firm int64) int64 {
	t.Helper()
	user := newActivityUser(t, ctx, "finance@example.test")
	// Reuse the seeded Administrator profile: tests.New commits the reference data once, so inserting a second one would collide on profiles_name_unique.
	profile, err := db.SelectOne[int64](ctx, "select id from profiles where name = 'Administrator'")
	if err != nil {
		t.Fatal(err)
	}

	band, err := db.SelectOne[int64](ctx, "select id from rate_bands where firm_id = ? order by id limit 1", firm)
	if err != nil {
		t.Fatal(err)
	}

	return insertID(t, ctx, "insert into firm_user (firm_id, user_id, profile_id, profile_name, rate_band_id) values (?, ?, ?, 'Administrator', ?)", firm, user, profile, band)
}

func TestRotationPassesTheImmutabilityTriggersOfGuardedTables(t *testing.T) {
	client, old, current := rotationClient(t, "aes-256-cbc")
	ctx := client.Context()
	firm := newFirm(t, ctx, "guarded")
	g := seedGuarded(t, ctx, old, firm)

	if _, err := sealed.Rotate(ctx, sealed.Options{}); err != nil {
		t.Fatalf("rotation must pass every immutability trigger: %v", err)
	}
	for table, id := range map[string]int64{"finance_titles": g.title, "finance_entries": g.entry} {
		if got, err := current.DecryptString(stored(t, ctx, "description", table, id)); err != nil || got != secretText {
			t.Errorf("%s.description: %v", table, err)
		}
	}
	assertConflictRotated(t, ctx, current, firm, g.conflict)
}

func assertConflictRotated(t *testing.T, ctx context.Context, current *crypt.Encrypter, firm, id int64) {
	t.Helper()
	doc, err := current.DecryptString(stored(t, ctx, "subject_document", "crm_conflict_records", id))
	want := sealed.Index(current.Keys()[0], sealed.LabelConflictDocument, firm, "98765432100")
	if err != nil || doc != "98765432100" || stored(t, ctx, "subject_document_index", "crm_conflict_records", id) != want {
		t.Errorf("crm_conflict_records: document and index must move together (%v)", err)
	}
	if _, err := current.DecryptString(stored(t, ctx, "subject_name", "crm_conflict_records", id)); err != nil {
		t.Errorf("subject_name: %v", err)
	}
}
