package feature_test

import (
	"context"
	"fmt"
	"sync"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/team"
	"github.com/luisfelipeluis49/actaz/tests"
)

// committedFirm builds a firm with two administrators in committed rows: the
// test transaction cannot show two goroutines the same data, so the rows live
// outside it and the cleanup deletes them again.
func committedFirm(t *testing.T, client *laraveltest.Client) (context.Context, models.Firm, [2]models.FirmUser) {
	t.Helper()

	ctx := db.Outside(client.Context())
	t.Cleanup(func() { removeCommitted(t, context.WithoutCancel(ctx)) })

	mustExec(t, ctx, `INSERT INTO profiles (name, label_pt, description, created_at, updated_at)
		VALUES ('ConcorrenciaAdmin', 'Administrador', 'x', now(), now())`)
	mustExec(t, ctx, `INSERT INTO permissions (key, area, description, created_at, updated_at)
		VALUES ('adm.users.manage', 'adm', 'x', now(), now()) ON CONFLICT (key) DO NOTHING`)
	mustExec(t, ctx, `INSERT INTO profile_permission (profile_id, permission_id)
		SELECT profiles.id, permissions.id FROM profiles, permissions
		WHERE profiles.name = 'ConcorrenciaAdmin' AND permissions.key = 'adm.users.manage'`)

	firm := models.Firm{Name: "Concorrência", Slug: "concorrencia"}
	fatal(t, model.Create(ctx, &firm))

	return ctx, firm, [2]models.FirmUser{committedAdmin(t, ctx, firm, "a"), committedAdmin(t, ctx, firm, "b")}
}

func committedAdmin(t *testing.T, ctx context.Context, firm models.Firm, tag string) models.FirmUser {
	t.Helper()

	user := models.User{Name: tag, Email: tag + "@concorrencia.example.test", Password: "x"}
	fatal(t, model.Create(ctx, &user))

	profile, err := model.Query[models.Profile]().WhereEq("name", "ConcorrenciaAdmin").First(ctx)
	fatal(t, err)

	member := models.FirmUser{FirmID: firm.ID, UserID: user.ID, ProfileID: profile.ID}
	fatal(t, model.Create(ctx, &member))

	return member
}

func mustExec(t *testing.T, ctx context.Context, query string) {
	t.Helper()

	_, err := db.Exec(ctx, query)
	fatal(t, err)
}

// cleanupSQL deletes what committedFirm wrote. access_reviews is append-only by
// trigger, so the cleanup disables that one trigger inside its own transaction
// (the table owner may; the lock and the DDL roll back together).
var cleanupSQL = []string{
	`ALTER TABLE access_reviews DISABLE TRIGGER access_reviews_append_only`,
	`DELETE FROM access_reviews WHERE firm_id IN (SELECT id FROM firms WHERE slug = 'concorrencia')`,
	`DELETE FROM firm_user WHERE firm_id IN (SELECT id FROM firms WHERE slug = 'concorrencia')`,
	`DELETE FROM firms WHERE slug = 'concorrencia'`,
	`DELETE FROM users WHERE email LIKE '%@concorrencia.example.test'`,
	`DELETE FROM profile_permission WHERE profile_id IN (SELECT id FROM profiles WHERE name = 'ConcorrenciaAdmin')`,
	`DELETE FROM profiles WHERE name = 'ConcorrenciaAdmin'`,
	`ALTER TABLE access_reviews ENABLE TRIGGER access_reviews_append_only`,
}

func removeCommitted(t *testing.T, ctx context.Context) {
	t.Helper()

	err := db.Transaction(ctx, func(ctx context.Context) error {
		for _, query := range cleanupSQL {
			if _, err := db.Exec(ctx, query); err != nil {
				return fmt.Errorf("%q: %w", query, err)
			}
		}

		return nil
	})
	if err != nil {
		t.Errorf("cleanup: %v", err)
	}
}

// TestTwoManagersSuspendingEachOtherNeverLeaveTheFirmWithoutOne runs the two
// suspensions at the same moment, many times. Without the firm lock both read
// "the other one is still active" and both succeed.
func TestTwoManagersSuspendingEachOtherNeverLeaveTheFirmWithoutOne(t *testing.T) {
	ctx, firm, members := committedFirm(t, tests.New(t))

	for round := range 25 {
		mustExec(t, ctx, `UPDATE firm_user SET active = true, status = 'ativo', revision = 1`)

		results := suspendEachOther(ctx, firm, members)

		if (results[0] == "") == (results[1] == "") {
			t.Fatalf("round %d: refusals %q, want exactly one", round, results)
		}

		active, err := db.Table("firm_user").Where("firm_id", "=", firm.ID).Where("status", "=", "ativo").Count(ctx)
		fatal(t, err)

		if active != 1 {
			t.Fatalf("round %d: %d active managers, want 1", round, active)
		}
	}
}

// suspendEachOther has each member suspend the other at once and returns the refusals.
func suspendEachOther(ctx context.Context, firm models.Firm, members [2]models.FirmUser) [2]string {
	var (
		wg      sync.WaitGroup
		results [2]string
	)

	for i := range members {
		wg.Go(func() { results[i] = suspendOther(ctx, firm, members[i], members[1-i]) })
	}

	wg.Wait()

	return results
}

// suspendOther has actor suspend target and returns the refusal, or the error text.
func suspendOther(ctx context.Context, firm models.Firm, actor, target models.FirmUser) string {
	refusal, err := team.Suspend(ctx, team.Change{
		FirmID: firm.ID, MemberID: target.ID, ActorUserID: actor.UserID, Revision: 1, Reason: "teste",
	})
	if err != nil {
		return "erro: " + err.Error()
	}

	return refusal
}
