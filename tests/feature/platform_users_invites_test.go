package feature_test

import (
	"fmt"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/mailtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/userlifecycle"
	"github.com/luisfelipeluis49/actaz/tests"
)

// invite sends an invitation through the HTTP form and returns the invitee's membership.
func invite(t *testing.T, firm *tests.Firm, name, email string) models.FirmUser {
	t.Helper()

	profile := profileIDOf(t, firm, tests.AutonomousLawyer)
	firm.Admin().Client().Post("/adm/users/convites", inviteForm(name, email, profile)).AssertRedirect("/adm/users")

	userID, found := userIDByEmail(t, firm, email)
	if !found {
		t.Fatal("the invited user was not created")
	}

	return membership(t, firm, userID)
}

func TestLifecycleInviteResendCancelAcceptAndExpiry(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	mails := mailtest.New(firm.Client)

	invited := invite(t, firm, "Dra. Helena", "helena@exemplo.com.br")
	if invited.Status != "convidado" || invited.Active {
		t.Fatalf("invited membership = %+v", invited)
	}
	firm.Guest().Post("/login", login("helena@exemplo.com.br", "password")).AssertInvalid("email")

	old := lastInviteToken(t, mails)
	resendAndAccept(t, firm, mails, invited, old)
	cancelAndExpire(t, firm)
}

func resendAndAccept(t *testing.T, firm *tests.Firm, mails *mailtest.Fake, invited models.FirmUser, old string) {
	t.Helper()

	firm.Admin().Client().Post(fmt.Sprintf("/adm/users/%d/convite/reenviar", invited.ID), revisionForm(invited.Revision)).
		AssertRedirect("/adm/users")
	if after := membership(t, firm, invited.UserID); after.Revision != 2 {
		t.Fatalf("revision = %d, want 2", after.Revision)
	}

	guest := firm.Guest()
	guest.Get("/convites/"+old).AssertOK().AssertInertia("Auth/AcceptInvite").AssertProp("valid", false)

	token := lastInviteToken(t, mails)
	guest.Get("/convites/"+token).AssertOK().AssertProp("valid", true)
	guest.Post("/convites/"+token, acceptNewForm("Dra. Helena Silva", "SenhaForte!123")).AssertRedirect("/erp")

	assertAccepted(t, firm, invited.UserID)
}

func assertAccepted(t *testing.T, firm *tests.Firm, userID int64) {
	t.Helper()

	if accepted := membership(t, firm, userID); accepted.Status != models.MemberActive || !accepted.Active {
		t.Fatalf("accepted membership = %+v", accepted)
	}
}

func cancelAndExpire(t *testing.T, firm *tests.Firm) {
	t.Helper()

	carlos := invite(t, firm, "Dr. Carlos", "carlos@exemplo.com.br")
	firm.Admin().Client().DeleteJSON(fmt.Sprintf("/adm/users/%d/convite", carlos.ID), map[string]any{"revision": carlos.Revision}).
		AssertRedirect("/adm/users")
	firm.Client.AssertDatabaseMissing("firm_user", db.Values{"id": carlos.ID})
	firm.Client.AssertDatabaseMissing("users", db.Values{"id": carlos.UserID})

	_, token, err := userlifecycle.Invite(firm.Client.Context(), userlifecycle.InviteParams{
		Firm: firm.Model, ActorUserID: firm.Admin().User.ID, Name: "Expirado", Email: "expirado@exemplo.com.br",
		ProfileID: profileIDOf(t, firm, tests.AutonomousLawyer), BaseOrigin: "http://localhost",
	})
	fatal2(t, err)
	expiredID, _ := userIDByEmail(t, firm, "expirado@exemplo.com.br")
	setExpiry(t, firm, membership(t, firm, expiredID).ID, 24*3600*1e9)
	firm.Guest().Post("/convites/"+fmt.Sprint(token), acceptNewForm("Expirado", "SenhaForte!123")).AssertInvalid("token")
}
