package feature_test

import (
	"fmt"
	"net/url"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/tests"
)

func oabStorePath(memberID int64) string { return fmt.Sprintf("/adm/users/%d/oab", memberID) }

func oabForm(number, state, kind string) url.Values {
	return url.Values{"number": {number}, "state": {state}, "kind": {kind}}
}

func oabCount(t testing.TB, firm *tests.Firm) int64 {
	t.Helper()

	count, err := db.SelectOne[int64](firm.Client.Context(), `SELECT COUNT(*) FROM member_oab_registrations WHERE firm_id = ?`,
		firm.Model.ID)
	if err != nil {
		t.Fatal(err)
	}

	return count
}

func TestAdminsRegisterPrincipalAndSupplementaryRegistrations(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin().Client(), firm.Lawyer()
	path := oabStorePath(lawyer.Membership.ID)

	admin.Post(path, oabForm("0999100", "SP", "principal")).AssertRedirect("/adm/users")
	admin.Post(path, oabForm("999100", "RJ", "supplementary")).AssertRedirect("/adm/users")

	assertRegistrationRows(firm, lawyer)

	page := admin.Get("/adm/users").AssertOK().AssertInertia("Erp/Adm/Users")
	if sections := page.Prop[[]string]("oab_sections"); len(sections) != 27 {
		t.Fatalf("oab_sections = %d", len(sections))
	}
	assertRegistrations(t, page.Prop[[]map[string]any]("members"), lawyer.User.ID, 2)
}

func assertRegistrationRows(firm *tests.Firm, lawyer *tests.Member) {
	firm.Client.AssertDatabaseHas("member_oab_registrations", db.Values{
		"firm_id": firm.Model.ID, "user_id": lawyer.User.ID, "number": "999100", "state": "SP", "kind": "principal", "active": true,
	})
	firm.Client.AssertDatabaseHas("member_oab_registrations", db.Values{"user_id": lawyer.User.ID, "state": "RJ", "kind": "supplementary"})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "oab_registration.created"})
}

func assertRegistrations(t *testing.T, members []map[string]any, userID int64, want int) {
	t.Helper()

	for _, member := range members {
		if int64(member["user_id"].(float64)) == userID {
			if got := len(member["oab_registrations"].([]any)); got != want {
				t.Fatalf("registrations = %d, want %d", got, want)
			}

			return
		}
	}

	t.Fatalf("member %d not listed", userID)
}

func TestTheStateMustBeOneOfThe27Sections(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, path := firm.Admin().Client(), oabStorePath(firm.Lawyer().Membership.ID)

	admin.Post(path, oabForm("999100", "XX", "principal")).AssertInvalidMessage("state", "Selecione uma das 27 seccionais da OAB.")
	admin.Post(path, oabForm("999100", "SP", "outro")).AssertInvalidMessage("kind", "Selecione um tipo de inscrição válido.")
	admin.Post(path, oabForm("12-AB", "SP", "principal")).AssertInvalidMessage("number",
		"Informe apenas os números da inscrição (e a letra final, se houver).")

	empty := admin.Post(path, oabForm("", "", "principal"))
	empty.AssertInvalidMessage("number", "Informe o número da inscrição.").AssertInvalidMessage("state", "Selecione a seccional.")

	if got := oabCount(t, firm); got != 0 {
		t.Fatalf("registrations = %d", got)
	}
}

func TestARegistrationIsUniqueWithinTheFirm(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.Lawyer()
	lawyer.OAB("999100", "SP")

	admin.Client().Post(oabStorePath(admin.Membership.ID), oabForm("999100", "SP", "principal")).
		AssertInvalidMessage("number", "Esta inscrição já está cadastrada no escritório.")

	// The same number in another section is another registration.
	admin.Client().Post(oabStorePath(admin.Membership.ID), oabForm("999300", "RJ", "principal")).AssertRedirect("/adm/users")

	// One active principal registration per member.
	admin.Client().Post(oabStorePath(lawyer.Membership.ID), oabForm("999101", "MG", "principal")).
		AssertInvalidMessage("kind", "Este membro já tem uma inscrição principal ativa; cadastre a nova como suplementar.")
}

func TestRegistrationsCanBeDeactivatedAndRemoved(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin().Client(), firm.Lawyer()
	registration := lawyer.OAB("999100", "PR")
	path := fmt.Sprintf("/adm/oab/%d", registration.ID)

	admin.Patch(path, url.Values{"active": {"false"}}).AssertRedirect("/adm/users")
	firm.Client.AssertDatabaseHas("member_oab_registrations", db.Values{"id": registration.ID, "active": false})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "oab_registration.deactivated"})

	admin.Delete(path).AssertRedirect("/adm/users")
	firm.Client.AssertDatabaseMissing("member_oab_registrations", db.Values{"id": registration.ID})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "oab_registration.deleted"})
}

func TestOtherFirmsAndNonAdminsAreRejectedOnOabRegistrations(t *testing.T) {
	t.Parallel()

	mine, theirs := tests.TwoFirms(t)
	admin, lawyer := mine.Admin().Client(), mine.Lawyer()
	foreign := theirs.Admin().OAB("999300", "RJ")
	foreignPath := fmt.Sprintf("/adm/oab/%d", foreign.ID)
	missing := "/adm/oab/999999999"

	acting := tests.JSON(mine.Admin().Client())
	off := map[string]any{"active": false}
	tests.AssertNotFound(t, acting.PatchJSON(foreignPath, off), acting.PatchJSON(missing, off))
	tests.AssertNotFound(t, acting.DeleteJSON(foreignPath), acting.DeleteJSON(missing))
	admin.Post(oabStorePath(theirs.Staff().Membership.ID), oabForm("999100", "SP", "principal")).AssertNotFound()
	mine.Client.AssertDatabaseHas("member_oab_registrations", db.Values{"id": foreign.ID, "active": true})

	// adm.users.manage is required: the autonomous lawyer profile does not hold it.
	lawyer.Client().Post(oabStorePath(lawyer.Membership.ID), oabForm("999100", "SP", "principal")).AssertForbidden()
	lawyer.Client().Patch(foreignPath, url.Values{"active": {"false"}}).AssertNotFound()
}
