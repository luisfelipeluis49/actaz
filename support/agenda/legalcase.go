package agenda

import (
	"context"

	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// The case visibility rule lives in support/legalcase; the agenda reads it
// through these names.
type (
	// Viewer is the signed-in member as the case visibility rule sees them.
	Viewer = legalcase.Viewer
	// CaseOption is a case the viewer may see, as the agenda lists it.
	CaseOption = legalcase.CaseOption
)

// PermissionCasesView is the key that opens the case list.
const PermissionCasesView = legalcase.PermissionView

// ErrNoMember means the request has no active membership.
var ErrNoMember = legalcase.ErrNoMember

// ViewerOf reads the viewer from the request's membership.
func ViewerOf(ctx context.Context) (Viewer, bool) { return legalcase.ViewerOf(ctx) }

// RequireViewer is ViewerOf for callers that must refuse a request without a membership.
func RequireViewer(ctx context.Context) (Viewer, error) { return legalcase.RequireViewer(ctx) }

// IsClosed reports whether the status keeps a case out of the link picker.
func IsClosed(status string) bool { return legalcase.IsClosed(status) }
