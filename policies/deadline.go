package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ViewDeadlines opens the deadline list and its details: `law.cases.view`.
func ViewDeadlines() auth.Ability[models.User] { return holds(PermissionCasesView) }

// CreateDeadline stores a computed deadline and reads the live preview:
// `law.cases.manage`.
func CreateDeadline() auth.Ability[models.User] { return holds(PermissionCasesManage) }

// WorkDeadline assigns, starts, and files a deadline: `law.cases.manage`.
func WorkDeadline() auth.Ability[models.User] { return holds(PermissionCasesManage) }

// DoubleCheckDeadline reviews a filing proof and completes or returns a
// deadline: `law.deadlines.double_check`.
func DoubleCheckDeadline() auth.Ability[models.User] {
	return holds(models.PermissionDeadlinesDoubleCheck)
}

// ViewFilingProof downloads a filing proof: `law.cases.view`.
func ViewFilingProof() auth.Ability[models.User] { return holds(PermissionCasesView) }
