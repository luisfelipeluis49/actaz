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

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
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
	User                *models.User `json:"user"`
	Permissions         []string     `json:"permissions"`
	CanReceiveFollowUps bool         `json:"can_receive_follow_ups"`
	IsAdministrator     bool         `json:"is_administrator"`
}

// Props returns the shared props of a request. Keys keep the Rust casing
// (copyrightYear next to supervisor_name), which the frontend reads.
func Props(r *web.Request) (inertia.Props, error) {
	return inertia.Props{
		"siteIdentity":    siteIdentity(r),
		"supervisor_name": nil,
		"notifications":   []Notification{},
		"copyrightYear":   copyrightYear(r),
		"name":            fw.From(r).App.Name,
		"status":          status(r),
		"auth":            authProp(r),
	}, nil
}

// authProp is the `auth` prop: the user and the permission keys of the
// membership the request acts as. A user without an active membership shows as
// a guest, as in the Rust middleware.
func authProp(r *web.Request) Auth {
	member := tenancy.From(r)
	if member == nil {
		return Auth{Permissions: []string{}}
	}

	return Auth{
		User:                models.CurrentUser(r),
		Permissions:         member.Permissions,
		CanReceiveFollowUps: canReceiveFollowUps(member),
		IsAdministrator:     member.Profile.Name == models.ProfileAdministrator,
	}
}

// canReceiveFollowUps is true for administrators, autonomous lawyers and
// supervised members.
func canReceiveFollowUps(member *tenancy.Member) bool {
	switch member.Profile.Name {
	case models.ProfileAdministrator, models.ProfileAutonomousLawyer:
		return true
	}

	return member.Membership.SupervisorMembershipID != nil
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
