// Package shared builds the props that every Inertia page receives, the Go
// equivalent of HandleInertiaRequests (docs/migration/contract/inertia.md).
package shared

import (
	"context"
	"time"

	fw "go.laravel.com/config"
	"go.laravel.com/date"
	"go.laravel.com/inertia"
	"go.laravel.com/web"
)

// Timezone is the zone of the copyright year, as in the Rust middleware.
const Timezone = "America/Sao_Paulo"

// Notification is one unread in-app notification. The table arrives with the
// ERP port; until then the list is always empty.
type Notification struct {
	ID int64 `json:"id"`
}

// Auth is the shared `auth` prop: a guest has no user and no permissions.
type Auth struct {
	User                *User    `json:"user"`
	Permissions         []string `json:"permissions"`
	CanReceiveFollowUps bool     `json:"can_receive_follow_ups"`
	IsAdministrator     bool     `json:"is_administrator"`
}

// User is the signed-in user, serialized without hidden columns.
type User struct {
	ID              int64      `json:"id"`
	Name            string     `json:"name"`
	Email           string     `json:"email"`
	EmailVerifiedAt *time.Time `json:"email_verified_at"`
	DeletedAt       *time.Time `json:"deleted_at"`
	CreatedAt       time.Time  `json:"created_at"`
	UpdatedAt       time.Time  `json:"updated_at"`
}

// Props returns the shared props of a request. Keys keep the Rust casing
// (copyrightYear next to supervisor_name), which the frontend reads.
func Props(r *web.Request) (inertia.Props, error) {
	return inertia.Props{
		"siteIdentity":    nil,
		"supervisor_name": nil,
		"notifications":   []Notification{},
		"copyrightYear":   copyrightYear(r),
		"name":            fw.From(r).App.Name,
		"status":          status(r),
		"auth":            guest(),
	}, nil
}

func guest() Auth {
	return Auth{Permissions: []string{}}
}

func copyrightYear(ctx context.Context) int {
	return date.Now(ctx).In(zone).Year()
}

// zone is loaded once; the embedded tzdata makes the lookup succeed on any host.
var zone = loadZone()

func loadZone() *time.Location {
	loaded, err := time.LoadLocation(Timezone)
	if err != nil {
		// Unreachable with time/tzdata embedded; UTC keeps the year right except around New Year...
		return time.UTC
	}

	return loaded
}

// status returns any because a missing flash must encode as null, not "".
// It is the session's flash message, set with Redirect...With("status", text) in Rust.
func status(r *web.Request) any {
	if !r.HasSession() {
		return nil
	}

	return r.Session().Get("status")
}
