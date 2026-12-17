package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/tests"
)

func TestCrossTenantReadsAndWritesAreBlocked(t *testing.T) {
	t.Parallel()

	mine, other := tests.TwoFirms(t)
	admin := tests.JSON(mine.Admin().Client())
	contact, legalCase := other.Contact(), other.Case()
	foreign := other.Admin().Membership

	admin.Get(fmt.Sprintf("/erp/crm/contacts/%d", contact.ID)).AssertNotFound()
	admin.Get(fmt.Sprintf("/erp/juridico/cases/%d", legalCase.ID)).AssertNotFound()
	admin.PatchJSON(fmt.Sprintf("/adm/users/%d", foreign.ID),
		map[string]any{"profile_id": profileIDOf(t, mine, tests.Collaborator), "revision": foreign.Revision}).AssertNotFound()
}

func TestRBACRestrictsAdminUsersPageAndLogsProfileUpdates(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, staff := firm.Admin(), firm.Staff()

	staff.Client().Get("/adm/users").AssertForbidden()
	assertUsersPage(t, admin)

	supervised := profileIDOf(t, firm, tests.SupervisedLawyer)
	admin.Client().Patch(fmt.Sprintf("/adm/users/%d", staff.Membership.ID), profileForm(supervised, staff.Membership.Revision)).
		AssertRedirect("/adm/users")

	firm.Client.AssertDatabaseHas("firm_user", db.Values{"id": staff.Membership.ID, "profile_id": supervised})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{
		"firm_id": firm.Model.ID, "user_id": admin.User.ID, "action": "firm_user.profile_updated", "subject_id": staff.User.ID,
	})
}

func assertUsersPage(t *testing.T, admin *tests.Member) {
	t.Helper()

	page := admin.Client().Get("/adm/users").AssertOK().AssertInertia("Erp/Adm/Users")
	if len(page.Prop[[]map[string]any]("members")) == 0 || len(page.Prop[[]map[string]any]("profiles")) == 0 {
		t.Fatal("members and profiles props must be filled")
	}
}

func TestLoginWritesTheActivityLogRow(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()

	firm.Guest().Post("/login", login(admin.User.Email, tests.Password)).AssertRedirect("/erp")
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": firm.Model.ID, "user_id": admin.User.ID, "action": "auth.login"})
}

func TestCreatingAContactScopesToTheFirmAndLogsActivity(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()

	admin.Client().Post("/erp/crm/contacts", map[string][]string{
		"name": {"Maria Silva"}, "email": {"maria@exemplo.com.br"}, "subject": {"Consultoria Trabalhista"},
	}).AssertRedirect("/erp/crm/contacts")

	firm.Client.AssertDatabaseHas("contacts", db.Values{"firm_id": firm.Model.ID, "name": "Maria Silva", "source": "manual"})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"firm_id": firm.Model.ID, "user_id": admin.User.ID, "action": "contact.created"})
}
