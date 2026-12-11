package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// PermissionStagnationManage sets the firm's stagnation thresholds (#31).
const PermissionStagnationManage = "law.stagnation.manage"

// ViewAlerts opens the "processos parados" page: `law.cases.view`.
func ViewAlerts() auth.Ability[models.User] { return holds(PermissionCasesView) }

// DismissAlert is `law.cases.manage`, or being the alert's responsible lawyer;
// both also need `law.cases.view`. Handlers load the alert through its visible
// case first, so a sealed case's alert is a 404 before this answers 403.
func DismissAlert(a *models.StagnationAlert) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if err := holds(PermissionCasesView)(ctx, user); err != nil {
			return err
		}
		if a.ResponsibleUserID != nil && *a.ResponsibleUserID == user.ID {
			return nil
		}

		return holds(PermissionCasesManage)(ctx, user)
	}
}

// CanDismiss reports whether the member may dismiss alerts they are not
// responsible for.
func CanDismiss(ctx context.Context, a models.StagnationAlert, user *models.User) bool {
	return a.IsOpen() && DismissAlert(&a)(ctx, user) == nil
}

// ManageStagnationRules lists, adds, changes and deletes thresholds:
// `law.stagnation.manage`.
func ManageStagnationRules() auth.Ability[models.User] { return holds(PermissionStagnationManage) }

// VisibleCase reports whether the member may see the case (for alert rows).
func VisibleCase(ctx context.Context, caseID int64) (bool, error) {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return false, nil //nolint:nilerr // no membership sees nothing
	}

	return viewer.CanViewCase(ctx, caseID)
}
