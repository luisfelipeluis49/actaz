package feature_test

import (
	"testing"

	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/tests"
)

const rustHashY = "$2y$12$BDtG0BXXCVbvPb/JxK2kgeenEe4PeLdRExiB.5Ta9fHUPBJJ.GJwC"

// rustHashB is a hash of "password" made by the bcrypt crate the Rust app hashes with.
const rustHashB = "$2b$12$CQTB5894NClmI.yDlSMbgOOgzJv9n7hBXoo0cdKonJ.bfvAD2SyUu"

const (
	wrongCredentials = "Essas credenciais não correspondem aos nossos registros."
	lockedOut        = "Muitas tentativas de login sem sucesso. Sua conta foi temporariamente bloqueada por 15 minutos."
)

// The demo data is the one case that still needs the whole seed.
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
	t.Parallel()

	admin := tests.NewFirm(t).Admin()

	admin.Firm.Guest().Post("/login", login(admin.User.Email, "errada")).
		AssertGuest().AssertInvalidMessage("email", wrongCredentials)
}

func TestHashesTheRustAppWroteKeepWorking(t *testing.T) {
	t.Parallel()

	admin := tests.NewFirm(t).Admin()

	for _, hashed := range []string{rustHashY, rustHashB} {
		setColumn(t, admin.Firm.Client, "users", admin.User.ID, "password", hashed)

		admin.Firm.Guest().Post("/login", login(admin.User.Email, tests.Password)).AssertAuthenticated()
	}
}

func TestFiveFailuresLockThePairEvenForTheRightPassword(t *testing.T) {
	t.Parallel()

	admin := tests.NewFirm(t).Admin()
	client := admin.Firm.Client.WithIP("203.0.113.9")

	for range 5 {
		client.Post("/login", login(admin.User.Email, "errada")).AssertGuest()
	}

	client.Post("/login", login(admin.User.Email, tests.Password)).
		AssertGuest().AssertInvalidMessage("email", lockedOut)

	client.WithIP("203.0.113.10").Post("/login", login(admin.User.Email, tests.Password)).AssertAuthenticated()
}

func TestARemovedUserCannotSignInAndSaysWhy(t *testing.T) {
	t.Parallel()

	admin := tests.NewFirm(t).Admin()
	setColumn(t, admin.Firm.Client, "users", admin.User.ID, "deleted_at", admin.Firm.Client.Now())

	admin.Firm.Guest().Post("/login", login(admin.User.Email, tests.Password)).
		AssertGuest().AssertInvalidMessage("email", "Sua conta está suspensa ou foi removida do escritório.")
}

func TestAUserWithoutAnActiveMembershipCannotSignIn(t *testing.T) {
	t.Parallel()

	staff := tests.NewFirm(t).Staff()
	setColumn(t, staff.Firm.Client, "firm_user", staff.Membership.ID, "status", "suspenso")

	staff.Firm.Guest().Post("/login", login(staff.User.Email, tests.Password)).
		AssertGuest().
		AssertInvalidMessage("email", "Sua conta está suspensa, removida ou aguardando aceite do convite.")
}

func TestLoggingOutEndsTheSession(t *testing.T) {
	t.Parallel()

	admin := tests.NewFirm(t).Admin()
	client := admin.Firm.Guest()
	client.Post("/login", login(admin.User.Email, tests.Password)).AssertAuthenticated()

	client.Post("/logout", nil).AssertGuest()
	client.Get("/erp").AssertRedirect("/login")
}

func TestAGuestIsSentToTheLoginPageAndASignedInUserAwayFromIt(t *testing.T) {
	t.Parallel()

	admin := tests.NewFirm(t).Admin()
	client := admin.Firm.Guest()

	tests.AssertUnauthenticated(t, client.Get("/erp"))
	client.Get("/login").AssertOK().AssertInertia("Auth/Login")

	client.Post("/login", login(admin.User.Email, tests.Password)).AssertAuthenticated()
	client.Get("/login").AssertRedirect("/erp")
}

func TestTheSharedPropsCarryThePermissionsOfTheProfile(t *testing.T) {
	t.Parallel()

	staff := tests.NewFirm(t).Staff()

	staff.Client().Get("/erp").AssertOK().AssertInertiaMatches(func(props *webtest.JSON) {
		props.Count("auth.permissions", 10).
			Equals("auth.is_administrator", false).
			Equals("auth.can_receive_follow_ups", false)
	})
}
