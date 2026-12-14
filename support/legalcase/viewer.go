// Package legalcase holds the one rule every case-linked query goes through:
// which cases a member may know exist (Rust LegalCase::visible_to, #28, #99).
// A case the member can see is in the current firm and either not sealed (and
// normal, or confidential with a grant), or sealed with the member on its
// allow-list, or sealed without strict secrecy with `law.cases.sealed.manage`,
// or the member holds `law.cases.all.view`. Anything else must look like a 404.
package legalcase

import (
	"context"
	"errors"
	"slices"

	"go.laravel.com/date"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys the agenda reads for the viewer.
const (
	PermissionView            = "law.cases.view"
	permissionAllCases        = "law.cases.all.view"
	permissionSealedManage    = "law.cases.sealed.manage"
	permissionConfidentialAll = "confidencial.ver_todos"
)

// Viewer is the signed-in member as the case visibility rule sees them.
type Viewer struct {
	UserID          int64
	FirmID          int64
	CanViewCases    bool
	allCases        bool
	sealedManage    bool
	confidentialAll bool
}

// ErrNoMember means the request has no active membership. The web group's
// tenancy.ActiveMember middleware ends such a session before any handler
// runs, so this is a defence in depth: a handler that reaches it refuses.
var ErrNoMember = errors.New("legalcase: the request has no active membership")

// ViewerOf reads the viewer from the request's membership. It is false for a
// guest or a user without an active membership, who can see nothing.
func ViewerOf(ctx context.Context) (Viewer, bool) {
	member := tenancy.From(ctx)
	if member == nil {
		return Viewer{}, false
	}

	return Viewer{
		UserID:          member.Membership.UserID,
		FirmID:          member.Firm.ID,
		CanViewCases:    member.Can(PermissionView),
		allCases:        member.Can(permissionAllCases),
		sealedManage:    member.Can(permissionSealedManage),
		confidentialAll: member.Can(permissionConfidentialAll),
	}, true
}

// visibleCasesSQL is the SQL of the IDs of the cases the viewer may know exist:
// not sealed and normal; not sealed and confidential with a grant; or sealed
// with the allow-list, the all-cases key or (non-strict) the sealed-manage key
// (Art. 189 CPC, Rust LegalCase::visible_to). The viewer's permission booleans
// are bound as parameters (?::boolean), like every other value.
const visibleCasesSQL = `SELECT legal_cases.id FROM legal_cases WHERE legal_cases.firm_id = ? AND (
(NOT legal_cases.is_sealed AND (legal_cases.confidentiality_level = 'normal' OR (legal_cases.confidentiality_level = 'confidencial' AND (
 legal_cases.responsible_user_id = ?
 OR legal_cases.id IN (SELECT legal_case_id FROM case_members WHERE firm_id = ? AND user_id = ?)
 OR legal_cases.id IN (SELECT legal_case_id FROM break_glass_requests WHERE firm_id = ? AND requester_user_id = ? AND status = 'approved' AND expires_at IS NOT NULL AND expires_at > ?)
 OR ?::boolean OR ?::boolean))))
OR (legal_cases.is_sealed AND (
 legal_cases.id IN (SELECT legal_case_id FROM case_members WHERE firm_id = ? AND user_id = ?)
 OR ?::boolean OR (NOT legal_cases.strict_seal AND ?::boolean))))`

// VisibleCaseIDs returns the subquery and its arguments for `id IN (...)`.
// The arguments follow the placeholders: firm and user, the allow-list and
// break-glass lookups, the two confidential keys, then the sealed ones.
func (v Viewer) VisibleCaseIDs(ctx context.Context) (string, []any) {
	now := date.Now(ctx).UTC()

	return visibleCasesSQL, []any{
		v.FirmID, v.UserID, v.FirmID, v.UserID, v.FirmID, v.UserID, now,
		v.confidentialAll, v.allCases, v.FirmID, v.UserID, v.allCases, v.sealedManage,
	}
}

// RequireViewer is ViewerOf for callers that must refuse a request without a
// membership instead of treating it as a viewer who sees nothing.
func RequireViewer(ctx context.Context) (Viewer, error) {
	viewer, ok := ViewerOf(ctx)
	if !ok {
		return Viewer{}, ErrNoMember
	}

	return viewer, nil
}

// ViewerFor resolves the case viewer for an explicit user and firm when there
// is no request membership on ctx (for background checks and tests).
func ViewerFor(ctx context.Context, userID, firmID int64) (Viewer, error) {
	if v, ok := ViewerOf(ctx); ok && v.UserID == userID && v.FirmID == firmID {
		return v, nil
	}
	rows, err := model.Query[models.FirmUser]().WhereEq("firm_id", firmID).WhereEq("user_id", userID).
		WhereEq("active", true).WhereEq("status", models.MemberActive).WhereNull("removed_at").Limit(1).Get(ctx)
	if err != nil || len(rows) == 0 {
		return Viewer{}, err
	}
	keys, err := tenancy.PermissionKeys(ctx, rows[0].ProfileID)
	if err != nil {
		return Viewer{}, err
	}

	return Viewer{
		UserID: userID, FirmID: firmID, CanViewCases: slices.Contains(keys, PermissionView),
		allCases: slices.Contains(keys, permissionAllCases), sealedManage: slices.Contains(keys, permissionSealedManage),
		confidentialAll: slices.Contains(keys, permissionConfidentialAll),
	}, nil
}
