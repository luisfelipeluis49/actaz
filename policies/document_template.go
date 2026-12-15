package policies

import (
	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// Permissions gating document template and clause operations (#66, ADR 0066).
const (
	PermissionManageTemplates = models.PermissionManageTemplates
	PermissionUseTemplates    = models.PermissionUseTemplates
)

// AccessDocumentTemplates allows viewing the templates page if the member can manage or use templates.
func AccessDocumentTemplates() auth.Ability[models.User] {
	return holds(PermissionManageTemplates, PermissionUseTemplates)
}

// ManageDocumentTemplates checks `modelos.gerir` in the current firm.
func ManageDocumentTemplates() auth.Ability[models.User] {
	return holds(PermissionManageTemplates)
}

// UseDocumentTemplates checks `modelos.usar` in the current firm.
func UseDocumentTemplates() auth.Ability[models.User] {
	return holds(PermissionUseTemplates)
}
