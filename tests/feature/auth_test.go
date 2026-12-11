package feature_test

import (
	"testing"

	"go.laravel.com/webtest"
)

const rustHashY = "$2y$12$BDtG0BXXCVbvPb/JxK2kgeenEe4PeLdRExiB.5Ta9fHUPBJJ.GJwC"

// rustHashB is a hash of "password" made by the bcrypt crate the Rust app hashes with.
const rustHashB = "$2b$12$CQTB5894NClmI.yDlSMbgOOgzJv9n7hBXoo0cdKonJ.bfvAD2SyUu"

func TestALoginSignsTheUserInAndLandsOnTheDashboard(t *testing.T) {
	client := seeded(t)
	user := userNamed(t, client, demoAdmin)

	client.Post("/login", login(demoAdmin, demoPassword)).
		AssertAuthenticatedAs(&user).
		AssertInertia("Erp/Dashboard").
		AssertProp("firm.slug", "gammaro-goncalves").
		AssertProp("auth.user.email", demoAdmin).
		AssertProp("auth.is_administrator", true)
}

func TestAWrongPasswordIsRefusedWithTheRustMessage(t *testing.T) {
	client := seeded(t)

	client.Post("/login", login(demoAdmin, "errada")).
		AssertGuest().
		AssertInvalidMessage("email", "Essas credenciais não correspondem aos nossos registros.")
}

func TestHashesTheRustAppWroteKeepWorking(t *testing.T) {
	client := seeded(t)
	user := userNamed(t, client, demoAdmin)

	for _, hashed := range []string{rustHashY, rustHashB} {
		setColumn(t, client, "users", user.ID, "password", hashed)

		client.NewBrowser().Post("/login", login(demoAdmin, demoPassword)).AssertAuthenticated()
	}
}

func TestFiveFailuresLockThePairEvenForTheRightPassword(t *testing.T) {
	client := seeded(t).WithIP("203.0.113.9")

	for range 5 {
		client.Post("/login", login(demoAdmin, "errada")).AssertGuest()
	}

	client.Post("/login", login(demoAdmin, demoPassword)).
		AssertGuest().
		AssertInvalidMessage("email", "Muitas tentativas de login sem sucesso. Sua conta foi temporariamente bloqueada por 15 minutos.")

	client.WithIP("203.0.113.10").Post("/login", login(demoAdmin, demoPassword)).AssertAuthenticated()
}

func TestARemovedUserCannotSignInAndSaysWhy(t *testing.T) {
	client := seeded(t)
	user := userNamed(t, client, demoAdmin)
	setColumn(t, client, "users", user.ID, "deleted_at", client.Now())

	client.Post("/login", login(demoAdmin, demoPassword)).
		AssertGuest().
		AssertInvalidMessage("email", "Sua conta está suspensa ou foi removida do escritório.")
}

func TestAUserWithoutAnActiveMembershipCannotSignIn(t *testing.T) {
	client := seeded(t)
	member := membershipOf(t, client, userNamed(t, client, demoCollaborator))
	setColumn(t, client, "firm_user", member.ID, "status", "suspenso")

	client.Post("/login", login(demoCollaborator, demoPassword)).
		AssertGuest().
		AssertInvalidMessage("email", "Sua conta está suspensa, removida ou aguardando aceite do convite.")
}

func TestLoggingOutEndsTheSession(t *testing.T) {
	client := seeded(t)
	client.Post("/login", login(demoAdmin, demoPassword)).AssertAuthenticated()

	client.Post("/logout", nil).AssertGuest()
	client.Get("/erp").AssertRedirect("/login")
}

func TestAGuestIsSentToTheLoginPageAndASignedInUserAwayFromIt(t *testing.T) {
	client := seeded(t)

	client.Get("/erp").AssertRedirect("/login")
	client.Get("/login").AssertOK().AssertInertia("Auth/Login")

	client.Post("/login", login(demoAdmin, demoPassword)).AssertAuthenticated()
	client.Get("/login").AssertRedirect("/erp")
}

func TestTheSharedPropsCarryThePermissionsOfTheProfile(t *testing.T) {
	client := seeded(t)
	user := userNamed(t, client, demoCollaborator)

	client.ActingAs(&user).Get("/erp").AssertOK().AssertInertiaMatches(func(props *webtest.JSON) {
		props.Count("auth.permissions", 10).
			Equals("auth.is_administrator", false).
			Equals("auth.can_receive_follow_ups", false)
	})
}
