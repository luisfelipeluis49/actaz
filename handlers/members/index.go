package members

import (
	"context"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/oab"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

type memberRecord struct {
	ID                     int64      `db:"id"`
	UserID                 int64      `db:"user_id"`
	Name                   string     `db:"name"`
	Email                  string     `db:"email"`
	ProfileID              int64      `db:"profile_id"`
	ProfileLabel           *string    `db:"label_pt"`
	SupervisionKind        *string    `db:"supervision_kind"`
	SupervisorMembershipID *int64     `db:"supervisor_membership_id"`
	Active                 bool       `db:"active"`
	Status                 string     `db:"status"`
	Removed                bool       `db:"removed"`
	LastAccessedAt         *time.Time `db:"last_accessed_at"`
	InvitedAt              *time.Time `db:"invited_at"`
	InviteExpiresAt        *time.Time `db:"invite_expires_at"`
	SuspendedAt            *time.Time `db:"suspended_at"`
	SuspensionReason       *string    `db:"suspension_reason"`
	Revision               int64      `db:"revision"`
}

const memberRecordsSQL = `SELECT fu.id, fu.user_id, u.name, u.email, fu.profile_id, p.label_pt, fu.supervision_kind,
		fu.supervisor_membership_id, fu.active, fu.status, (fu.removed_at IS NOT NULL) AS removed, fu.last_accessed_at,
		fu.invited_at, fu.invite_expires_at, fu.suspended_at, fu.suspension_reason, fu.revision
	FROM firm_user fu JOIN users u ON u.id = fu.user_id LEFT JOIN profiles p ON p.id = fu.profile_id
	WHERE fu.firm_id = ? ORDER BY fu.id`

// Index handles GET /adm/users: the team page.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageMembers()); err != nil {
		return web.Fail(err)
	}

	page, err := buildUsersPage(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildUsersPage(r *web.Request) (pages.Users, error) {
	member := tenancy.From(r)
	canDistribute := auth.Authorize(r, policies.ManageDistribution()) == nil
	rows, err := memberRows(r, member.Firm.ID, canDistribute)
	if err != nil {
		return pages.Users{}, err
	}

	profiles, err := profileRows(r)
	if err != nil {
		return pages.Users{}, err
	}

	overrides, err := sod.ActiveOverrides(r, member.Firm.ID)

	return pages.Users{
		CurrentUserID: models.CurrentUser(r).ID, Firm: member.Firm, Members: rows, Profiles: profiles,
		OabSections: oab.Sections, CanManageDistribution: canDistribute, SodRules: sod.Specs(), SodOverrides: overrides,
	}, err
}

func memberRows(ctx context.Context, firmID int64, withAreas bool) ([]pages.TeamMemberRow, error) {
	records, err := db.Select[memberRecord](ctx, memberRecordsSQL, firmID)
	if err != nil {
		return nil, err
	}

	registrations, areas, err := memberRelations(ctx, firmID, withAreas)
	if err != nil {
		return nil, err
	}

	rows := make([]pages.TeamMemberRow, 0, len(records))
	for _, rec := range records {
		rows = append(rows, memberRow(rec, registrations[rec.UserID], areas[rec.ID]))
	}

	return rows, nil
}

func memberRelations(ctx context.Context, firmID int64, withAreas bool) (map[int64][]pages.OabRegistrationRow, map[int64][]string, error) {
	registrations, err := oabByUser(ctx, firmID)
	if err != nil || !withAreas {
		return registrations, map[int64][]string{}, err
	}

	areas, err := areasByMember(ctx, firmID)

	return registrations, areas, err
}

func nonNil[T any](items []T) []T {
	if items == nil {
		return []T{}
	}

	return items
}

func memberRow(rec memberRecord, registrations []pages.OabRegistrationRow, areas []string) pages.TeamMemberRow {
	label := "—"
	if rec.ProfileLabel != nil {
		label = *rec.ProfileLabel
	}

	return pages.TeamMemberRow{
		ID: rec.ID, UserID: rec.UserID, Name: rec.Name, Email: rec.Email, ProfileID: rec.ProfileID, ProfileLabel: label,
		SupervisionKind: rec.SupervisionKind, SupervisorMembershipID: rec.SupervisorMembershipID, Active: rec.Active,
		Status: rec.Status, Removed: rec.Removed, LastAccessedAt: pages.Stamp(rec.LastAccessedAt),
		InvitedAt: pages.Stamp(rec.InvitedAt), InviteExpiresAt: pages.Stamp(rec.InviteExpiresAt),
		SuspendedAt: pages.Stamp(rec.SuspendedAt), SuspensionReason: rec.SuspensionReason, Revision: rec.Revision,
		OabRegistrations: nonNil(registrations), PracticeAreas: nonNil(areas),
	}
}
