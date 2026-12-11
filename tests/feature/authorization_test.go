package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/auth"
	fw "go.laravel.com/config"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/tests"
)

func suspension(revision int64) map[string]any {
	return map[string]any{"revision": revision, "reason": "Férias prolongadas"}
}

func suspendPath(memberID int64) string {
	return fmt.Sprintf("/adm/users/%d/suspender", memberID)
}

// suspendTarget creates the member to suspend in the given firm.
func suspendTarget(_ testing.TB, firm *tests.Firm) tests.Target {
	member := firm.Staff().Membership

	return tests.Target{ID: member.ID, Body: suspension(member.Revision)}
}

// memberState is what a refused suspension must leave untouched.
func memberState(t testing.TB, firm *tests.Firm, id int64) any {
	member, err := model.Find[models.FirmUser](firm.Client.Context(), id)
	if err != nil {
		t.Fatal(err)
	}

	return member
}

// The matrix is the whole guest, no-permission, wrong-firm and permitted
// contract of a route in one row.
func TestTheMemberRoutesObeyTheSecurityMatrix(t *testing.T) {
	tests.RunSecurityMatrix(t, []tests.Endpoint{{
		Name:       "suspend a member",
		Method:     tests.MethodPost,
		Path:       "/adm/users/{id}/suspender",
		Permission: policies.PermissionManageUsers,
		Create:     suspendTarget,
		State:      memberState,
	}})
}

func TestAnotherFirmsMemberIsNotSuspended(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	foreign := theirs.Staff().Membership

	acting := tests.JSON(mine.Admin().Client())
	tests.AssertNotFound(t,
		acting.PostJSON(suspendPath(foreign.ID), suspension(foreign.Revision)),
		acting.PostJSON(suspendPath(999_999_999), suspension(1)))

	mine.Client.AssertDatabaseHas("firm_user", db.Values{"id": foreign.ID, "status": models.MemberActive})
}

func TestSuspendingAMemberBumpsTheRevisionAndEndsTheirAccess(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, staff := firm.Admin(), firm.Staff()
	member := staff.Membership

	admin.Client().Post(suspendPath(member.ID), nil).AssertInvalid("revision")
	admin.Client().PostJSON(suspendPath(member.ID), suspension(member.Revision)).AssertRedirect("/adm/users")

	firm.Client.AssertDatabaseHas("firm_user", db.Values{"id": member.ID, "status": "suspenso", "revision": 2})
	firm.Guest().Post("/login", login(staff.User.Email, tests.Password)).AssertGuest()
	staff.Client().Get("/erp").AssertForbidden()
}

func TestASuspensionWithAStaleRevisionIsRefused(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	member := firm.Staff().Membership

	firm.Admin().Client().PostJSON(suspendPath(member.ID), suspension(member.Revision+5)).
		AssertInvalidMessage("member", "Os dados deste membro foram alterados em outra aba. Atualize a página e tente novamente.")
}

func userRoutes(route *routing.Router, _ *fw.Config) {
	route.Middleware(auth.Authenticate{}).Get("/_test/users/{user}", func(r *web.Request) *web.Response {
		user, err := model.FromRoute[models.User](r, "user")
		if err != nil {
			return web.Fail(err)
		}

		if err := auth.Authorize(r, policies.ViewUser(&user)); err != nil {
			return web.Fail(err)
		}

		return web.JSON(user)
	})
}

func userPath(id int64) string { return fmt.Sprintf("/_test/users/%d", id) }

// userFirms returns two firms of an application that serves /_test/users/{user}.
func userFirms(t *testing.T) (*tests.Firm, *tests.Firm) {
	t.Helper()

	mine := tests.FirmIn(t, tests.NewWithRoutes(t, userRoutes))

	return mine, mine.Another()
}

func TestAUserOfAnotherFirmIsNotFoundForAnAdministrator(t *testing.T) {
	t.Parallel()

	mine, theirs := userFirms(t)
	acting := tests.JSON(mine.Admin().Client())

	tests.AssertNotFound(t, acting.Get(userPath(theirs.Admin().User.ID)), acting.Get(userPath(999_999_999)))
}

func TestOnlyTeamManagersAndTheUserThemselvesSeeAUser(t *testing.T) {
	t.Parallel()

	firm, _ := userFirms(t)
	admin, staff := firm.Admin(), firm.Staff()

	tests.JSON(admin.Client()).Get(userPath(staff.User.ID)).AssertOK()
	tests.JSON(staff.Client()).Get(userPath(staff.User.ID)).AssertOK()
	tests.JSON(staff.Client()).Get(userPath(admin.User.ID)).AssertNotFound()
}

func TestAUserResponseNeverCarriesTheHashOrTheRememberToken(t *testing.T) {
	t.Parallel()

	firm, _ := userFirms(t)
	staff := firm.Staff()
	setColumn(t, firm.Client, "users", staff.User.ID, "remember_token", "segredo-do-token")

	res := tests.JSON(firm.Admin().Client()).Get(userPath(staff.User.ID)).AssertOK().
		AssertDontSee(staff.User.Password).AssertDontSee("segredo-do-token").
		AssertDontSee(`"password"`).AssertDontSee("remember_token")
	tests.AssertNoLeak(t, res, "password", "remember_token", staff.User.Password, "segredo-do-token")
}

func TestInertiaPropsNeverCarryTheHashOrTheRememberToken(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	setColumn(t, firm.Client, "users", admin.User.ID, "remember_token", "segredo-do-token")

	res := admin.Client().Get("/erp").AssertOK().
		AssertPropMissing("auth.user.password").AssertPropMissing("auth.user.remember_token").
		AssertDontSee(admin.User.Password).AssertDontSee("segredo-do-token")
	tests.AssertNoLeak(t, res, "password", "remember_token", admin.User.Password, "segredo-do-token")
}
