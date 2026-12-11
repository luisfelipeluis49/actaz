package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/auth"
	fw "go.laravel.com/config"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/routing"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/tests"
)

// asJSON makes the client ask for JSON, as an API client does.
func asJSON(c *laraveltest.Client) *laraveltest.Client {
	return c.WithHeader("Accept", "application/json")
}

func suspendPath(memberID int64) string {
	return fmt.Sprintf("/adm/users/%d/suspender", memberID)
}

func suspension(revision int64) map[string]any {
	return map[string]any{"revision": revision, "reason": "Férias prolongadas"}
}

func TestAGuestGets401OnAProtectedJSONRoute(t *testing.T) {
	client := asJSON(seeded(t))
	member := membershipOf(t, client, userNamed(t, client, demoCollaborator))

	client.PostJSON(suspendPath(member.ID), suspension(member.Revision)).AssertUnauthorized()
}

func TestAMemberWithoutThePermissionGets403(t *testing.T) {
	client := seeded(t)
	collaborator := userNamed(t, client, demoCollaborator)
	member := membershipOf(t, client, collaborator)

	asJSON(client.ActingAs(&collaborator)).
		PostJSON(suspendPath(member.ID), suspension(member.Revision)).AssertForbidden()
}

func TestAnotherFirmsMemberAnswersLikeAnIDThatDoesNotExist(t *testing.T) {
	client := seeded(t)
	rival := otherFirm(t, client)
	admin := userNamed(t, client, demoAdmin)
	acting := asJSON(client.ActingAs(&admin))

	foreign := acting.PostJSON(suspendPath(rival.Member.ID), suspension(1)).AssertNotFound()
	missing := acting.PostJSON(suspendPath(999_999), suspension(1)).AssertNotFound()

	if foreign.Body != missing.Body {
		t.Fatalf("a foreign member answers %q, a missing one %q", foreign.Body, missing.Body)
	}

	client.AssertDatabaseHas("firm_user", map[string]any{"id": rival.Member.ID, "status": "ativo"})
}

func TestSuspendingAMemberBumpsTheRevisionAndEndsTheirAccess(t *testing.T) {
	client := seeded(t)
	admin := userNamed(t, client, demoAdmin)
	collaborator := userNamed(t, client, demoCollaborator)
	member := membershipOf(t, client, collaborator)

	client.ActingAs(&admin).Post(suspendPath(member.ID), nil).AssertInvalid("revision")
	client.ActingAs(&admin).PostJSON(suspendPath(member.ID), suspension(member.Revision)).
		AssertRedirect("/adm/users")

	client.AssertDatabaseHas("firm_user", map[string]any{"id": member.ID, "status": "suspenso", "revision": 2})
	client.NewBrowser().Post("/login", login(demoCollaborator, demoPassword)).AssertGuest()
	client.ActingAs(&collaborator).Get("/erp").AssertForbidden()
}

func TestASuspensionWithAStaleRevisionIsRefused(t *testing.T) {
	client := seeded(t)
	admin := userNamed(t, client, demoAdmin)
	member := membershipOf(t, client, userNamed(t, client, demoCollaborator))

	client.ActingAs(&admin).PostJSON(suspendPath(member.ID), suspension(member.Revision+5)).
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

func TestAUserOfAnotherFirmIsNotFoundForAnAdministrator(t *testing.T) {
	client := tests.NewWithRoutes(t, userRoutes).Seed()
	rival := otherFirm(t, client)
	admin := userNamed(t, client, demoAdmin)
	acting := asJSON(client.ActingAs(&admin))

	foreign := acting.Get(userPath(rival.Admin.ID)).AssertNotFound()
	missing := acting.Get(userPath(999_999)).AssertNotFound()

	if foreign.Body != missing.Body {
		t.Fatalf("a foreign user answers %q, a missing one %q", foreign.Body, missing.Body)
	}
}

func TestOnlyTeamManagersAndTheUserThemselvesSeeAUser(t *testing.T) {
	client := tests.NewWithRoutes(t, userRoutes).Seed()
	admin := userNamed(t, client, demoAdmin)
	collaborator := userNamed(t, client, demoCollaborator)

	asJSON(client.ActingAs(&admin)).Get(userPath(collaborator.ID)).AssertOK()
	asJSON(client.ActingAs(&collaborator)).Get(userPath(collaborator.ID)).AssertOK()
	asJSON(client.ActingAs(&collaborator)).Get(userPath(admin.ID)).AssertNotFound()
}

func TestAUserResponseNeverCarriesTheHashOrTheRememberToken(t *testing.T) {
	client := tests.NewWithRoutes(t, userRoutes).Seed()
	admin := userNamed(t, client, demoAdmin)
	collaborator := userNamed(t, client, demoCollaborator)
	setColumn(t, client, "users", collaborator.ID, "remember_token", "segredo-do-token")

	asJSON(client.ActingAs(&admin)).Get(userPath(collaborator.ID)).AssertOK().
		AssertDontSee(collaborator.Password).AssertDontSee("segredo-do-token").
		AssertDontSee(`"password"`).AssertDontSee("remember_token")
}

func TestInertiaPropsNeverCarryTheHashOrTheRememberToken(t *testing.T) {
	client := seeded(t)
	admin := userNamed(t, client, demoAdmin)
	setColumn(t, client, "users", admin.ID, "remember_token", "segredo-do-token")

	client.ActingAs(&admin).Get("/erp").AssertOK().
		AssertPropMissing("auth.user.password").AssertPropMissing("auth.user.remember_token").
		AssertDontSee(admin.Password).AssertDontSee("segredo-do-token")
}
