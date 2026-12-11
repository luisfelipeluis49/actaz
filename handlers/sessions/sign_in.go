package sessions

import (
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// fallbackPath is where a login lands when no page was intended.
const fallbackPath = "/erp"

// signIn applies the account rules after the password matched, then starts the
// session. A removed user, a user without an active membership and a user with
// two-factor authentication enabled are refused: this wave has no second
// factor, so a password alone must not open their session.
func signIn(r *web.Request, user *models.User, remember bool) *web.Response {
	if user.DeletedAt != nil {
		return web.Invalid("email", msgRemoved)
	}

	member, err := tenancy.Resolve(r, user.ID, 0)
	if err != nil {
		return web.Fail(err)
	}

	if member == nil {
		return web.Invalid("email", msgNoMember)
	}

	if enabled, err := twoFactorEnabled(r, user.ID); err != nil || enabled {
		return twoFactorOrFail(err)
	}

	return start(r, user, member, remember)
}

func twoFactorOrFail(err error) *web.Response {
	if err != nil {
		return web.Fail(err)
	}

	return web.Invalid("email", msgTwoFactor)
}

func twoFactorEnabled(r *web.Request, userID int64) (bool, error) {
	_, err := db.SelectOne[struct {
		One int `db:"one"`
	}](r, `SELECT 1 AS one FROM user_two_factor WHERE user_id = ? AND enabled_at IS NOT NULL LIMIT 1`, userID)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}

	return err == nil, err
}

// start logs the user in and records the firm and the session clock.
func start(r *web.Request, user *models.User, member *tenancy.Member, remember bool) *web.Response {
	if err := auth.Login(r, user, remember); err != nil {
		return web.Fail(err)
	}

	now := date.Now(r)
	session := r.Session()
	session.Put(tenancy.SessionFirmID, member.Firm.ID)
	session.Put(tenancy.SessionStartedAt, now.Unix())
	session.Put(tenancy.SessionLastActivity, now.Unix())

	_, _ = db.Exec(r, `UPDATE firm_user SET last_accessed_at = ? WHERE id = ? AND status = 'ativo'`,
		now, member.Membership.ID)

	return auth.RedirectIntended(fallbackPath)
}

// Destroy signs the user out, clears the history the browser may restore and
// returns to the login page.
func Destroy(r *web.Request) *web.Response {
	if err := auth.Logout(r); err != nil {
		return web.Fail(err)
	}

	inertia.ClearHistory(r)

	return web.Redirect("/login")
}
