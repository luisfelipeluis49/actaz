// Package agenda holds the read side of the shared Agenda & Tasks board: who
// may see which case, the date ranges of the views and the merged agenda
// items. The write side lives in handlers/agenda.
//
// The case visibility rule here is a stand-in for the helper of the cases
// module (Rust LegalCase::visible_to). It is a faithful copy; replace it when
// that module is ported (docs/migration/agenda-gaps.md).
package agenda

import (
	"context"
	"errors"

	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys the agenda reads for the viewer.
const (
	PermissionCasesView       = "law.cases.view"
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
var ErrNoMember = errors.New("agenda: the request has no active membership")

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
		CanViewCases:    member.Can(PermissionCasesView),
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
