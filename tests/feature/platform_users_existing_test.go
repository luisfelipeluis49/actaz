package feature_test

import (
	"net/url"
	"strings"
	"testing"

	"go.laravel.com/laraveltest"
	"go.laravel.com/mailtest"

	"github.com/luisfelipeluis49/actaz/tests"
)

// inviteExisting invites a user of another firm and returns the token.
func inviteExisting(t *testing.T, target *tests.Firm, invitee *tests.Member) (string, *mailtest.Fake) {
	t.Helper()

	mails := mailtest.New(target.Client)
	profile := profileIDOf(t, target, tests.AutonomousLawyer)
	target.Admin().Client().Post("/adm/users/convites", inviteForm("Nome Atacante", invitee.User.Email, profile)).AssertRedirect("/adm/users")

	return lastInviteToken(t, mails), mails
}

func assertMaskedInvite(t *testing.T, guest *laraveltest.Client, token, email string) {
	t.Helper()

	show := guest.Get("/convites/" + token).AssertOK().AssertInertia("Auth/AcceptInvite")
	show.AssertProp("is_existing_user", true)
	if strings.Contains(show.Body, email) {
		t.Fatal("the full e-mail of the existing user leaked")
	}
}

func rejectTakeover(guest *laraveltest.Client, token string) {
	attack := url.Values{"name": {"Hacked"}, "password": {"NewAttackerPass!123"}, "password_confirmation": {"NewAttackerPass!123"}}
	guest.Post("/convites/"+token, attack).AssertInvalid("current_password")
	guest.Post("/convites/"+token, url.Values{"current_password": {"wrong-password"}}).AssertInvalid("current_password")
}

func TestExistingAccountInvitePreventsTakeoverAndThrottles(t *testing.T) {
	mine, other := tests.TwoFirms(t)
	victim := mine.Lawyer()
	token, _ := inviteExisting(t, other, victim)
	guest := other.Guest()

	assertMaskedInvite(t, guest, token, victim.User.Email)
	rejectTakeover(guest, token)

	guest.Post("/convites/"+token, url.Values{"current_password": {tests.Password}}).AssertRedirect("/erp")
	assertAccepted(t, other, victim.User.ID)

	for range 10 {
		guest.Get("/convites/rate-limit-probe")
	}
	guest.Get("/convites/rate-limit-probe").AssertStatus(429)
}

func TestExistingAccountInviteAcceptHonoursTheLoginLockout(t *testing.T) {
	mine, other := tests.TwoFirms(t)
	victim := mine.Lawyer()
	token, _ := inviteExisting(t, other, victim)
	guest := other.Guest()

	for range 5 {
		guest.Post("/convites/"+token, url.Values{"current_password": {"wrong-password"}}).AssertInvalid("current_password")
	}
	guest.Post("/convites/"+token, url.Values{"current_password": {tests.Password}}).AssertInvalid("current_password")

	if m := membership(t, other, victim.User.ID); m.Active {
		t.Fatalf("the locked-out accept must leave the membership invited: %+v", m)
	}
}
