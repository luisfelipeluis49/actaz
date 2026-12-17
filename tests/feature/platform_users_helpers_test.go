package feature_test

import (
	"fmt"
	"net/url"
	"strings"
	"testing"
	"time"

	"go.laravel.com/db"
	"go.laravel.com/mailtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/membermail"
	"github.com/luisfelipeluis49/actaz/tests"
)

// profileIDOf is the ID of one of the four profiles.
func profileIDOf(t testing.TB, firm *tests.Firm, name string) int64 {
	t.Helper()

	id, err := db.SelectOne[int64](firm.Client.Context(), `SELECT id FROM profiles WHERE name = ?`, name)
	fatal2(t, err)

	return id
}

func fatal2(t testing.TB, err error) {
	t.Helper()

	if err != nil {
		t.Fatal(err)
	}
}

// membership loads the membership of a user in a firm (any status).
func membership(t testing.TB, firm *tests.Firm, userID int64) models.FirmUser {
	t.Helper()

	row, err := db.SelectOne[models.FirmUser](firm.Client.Context(),
		`SELECT * FROM firm_user WHERE firm_id = ? AND user_id = ?`, firm.Model.ID, userID)
	fatal2(t, err)

	return row
}

func userIDByEmail(t testing.TB, firm *tests.Firm, email string) (int64, bool) {
	t.Helper()

	rows, err := db.Select[int64](firm.Client.Context(), `SELECT id FROM users WHERE email = ?`, email)
	fatal2(t, err)

	if len(rows) == 0 {
		return 0, false
	}

	return rows[0], true
}

func inviteForm(name, email string, profileID int64) url.Values {
	return url.Values{"name": {name}, "email": {email}, "profile_id": {fmt.Sprint(profileID)}}
}

func revisionForm(revision int64) url.Values { return url.Values{"revision": {fmt.Sprint(revision)}} }

// lastInviteToken is the token in the accept link of the newest invitation e-mail.
func lastInviteToken(t testing.TB, mails *mailtest.Fake) string {
	t.Helper()

	sent := mails.Sent[membermail.Invite]()
	if len(sent) == 0 {
		t.Fatal("no invitation e-mail was sent")
	}

	_, token, found := strings.Cut(sent[len(sent)-1].Mailable.AcceptURL, "/convites/")
	if !found {
		t.Fatal("no token in the accept link")
	}

	return token
}

func setExpiry(t testing.TB, firm *tests.Firm, memberID int64, ago time.Duration) {
	t.Helper()

	_, err := db.Exec(firm.Client.Context(), `UPDATE firm_user SET invite_expires_at = now() - ? * interval '1 second' WHERE id = ?`,
		int64(ago.Seconds()), memberID)
	fatal2(t, err)
}

func acceptNewForm(name, password string) url.Values {
	return url.Values{"name": {name}, "password": {password}, "password_confirmation": {password}}
}

func revisionlessForm(profileID int64) url.Values {
	return url.Values{"profile_id": {fmt.Sprint(profileID)}}
}

func profileForm(profileID, revision int64) url.Values {
	return url.Values{"profile_id": {fmt.Sprint(profileID)}, "revision": {fmt.Sprint(revision)}}
}

func relaxForm(ruleKey string) url.Values {
	return url.Values{"rule_key": {ruleKey}, "justification": {"Escritório individual com único sócio administrador."}}
}
