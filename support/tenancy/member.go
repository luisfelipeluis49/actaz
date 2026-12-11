package tenancy

import (
	"context"
	"database/sql"
	"errors"
	"net/http"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
)

// Session keys the login writes and the middleware reads.
const (
	SessionFirmID       = "current_firm_id"
	SessionStartedAt    = "session_started_at"
	SessionLastActivity = "session_last_activity_at"
)

// accessWindow is how often last_accessed_at is refreshed.
const accessWindow = 15 * time.Minute

// ActiveMember resolves the firm and membership of the signed-in user for the
// rest of the request. A signed-in user without an active membership
// (suspended, removed, invited only) loses the session and gets a 403, as the
// Rust ensure_active_membership does. Guests pass through. It belongs in the
// web group after auth.Session and before the Inertia middleware.
type ActiveMember struct{}

// Handle puts the member in the request's context.
func (ActiveMember) Handle(r *web.Request, next web.Next) *web.Response {
	user := models.CurrentUser(r)
	if user == nil || r.URL.Path == "/logout" {
		return next(r)
	}

	member, err := Resolve(r, user.ID, sessionFirm(r))
	if err != nil {
		return web.Fail(err)
	}

	if member == nil {
		return refuseWithoutMembership(r)
	}

	touch(r, member)

	return next(r.WithContext(With(r.Context(), member)))
}

// refuseWithoutMembership ends the session of a user who may no longer act.
func refuseWithoutMembership(r *web.Request) *web.Response {
	r.Session().Invalidate()

	return web.Abort(http.StatusForbidden)
}

func sessionFirm(r *web.Request) int64 {
	id, _ := r.Session().Value[int64](SessionFirmID)

	return id
}

// Resolve loads the user's active membership: the one in firmID when it is
// positive, otherwise the oldest. It returns nil when there is none.
func Resolve(ctx context.Context, userID, firmID int64) (*Member, error) {
	query := model.Query[models.FirmUser]().WhereEq("user_id", userID).
		WhereEq("active", true).WhereEq("status", models.MemberActive).WhereNull("removed_at")
	if firmID > 0 {
		query = query.WhereEq("firm_id", firmID)
	}

	membership, err := query.OrderBy("id").First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	if err != nil {
		return nil, err
	}

	return load(ctx, membership)
}

func load(ctx context.Context, membership models.FirmUser) (*Member, error) {
	firm, err := model.Find[models.Firm](ctx, membership.FirmID)
	if err != nil {
		return nil, err
	}

	profile, err := model.Find[models.Profile](ctx, membership.ProfileID)
	if err != nil {
		return nil, err
	}

	keys, err := PermissionKeys(ctx, profile.ID)

	return &Member{Firm: firm, Membership: membership, Profile: profile, Permissions: keys}, err
}

type keyRow struct {
	Key string `db:"key"`
}

// PermissionKeys returns the keys a profile holds, sorted.
func PermissionKeys(ctx context.Context, profileID int64) ([]string, error) {
	rows, err := db.Select[keyRow](ctx, `SELECT permissions.key FROM permissions
		JOIN profile_permission ON profile_permission.permission_id = permissions.id
		WHERE profile_permission.profile_id = ? ORDER BY permissions.key`, profileID)

	keys := make([]string, 0, len(rows))
	for _, row := range rows {
		keys = append(keys, row.Key)
	}

	return keys, err
}

// touch records the activity time in the session and, at most every 15
// minutes, on the membership.
func touch(r *web.Request, member *Member) {
	now := date.Now(r)
	r.Session().Put(SessionLastActivity, now.Unix())

	last := member.Membership.LastAccessedAt
	if last != nil && now.Sub(*last) < accessWindow {
		return
	}

	_, _ = db.Exec(r, `UPDATE firm_user SET last_accessed_at = ? WHERE id = ? AND status = 'ativo'`,
		now, member.Membership.ID)
}
