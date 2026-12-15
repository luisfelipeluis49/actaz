package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ManageProcessMonitoring checks whether the member holds `monitoramento.gerir`.
func ManageProcessMonitoring() auth.Ability[models.User] {
	return holds(models.PermissionMonitorManage)
}
