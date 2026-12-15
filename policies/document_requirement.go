package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// PermissionValidateDocuments gates managing and validating required case documents.
const PermissionValidateDocuments = "documentos.validar"

// ViewDocumentRequirements checks `documentos.validar` or `law.cases.view`.
func ViewDocumentRequirements() auth.Ability[models.User] {
	return holds(PermissionValidateDocuments, PermissionCasesView)
}

// ManageDocumentRequirements checks `documentos.validar` in the current firm.
func ManageDocumentRequirements() auth.Ability[models.User] {
	return holds(PermissionValidateDocuments)
}

// ValidateDocumentRequirement checks `documentos.validar` and firm ownership.
func ValidateDocumentRequirement(req *models.DocumentRequirement) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !inCurrentFirm(ctx, req.FirmID) {
			return auth.DenyAsNotFound()
		}

		return auth.Allow(tenancy.Can(ctx, PermissionValidateDocuments))
	}
}

// DecideDocumentRequirement checks `documentos.validar` and firm ownership.
func DecideDocumentRequirement(req *models.DocumentRequirement) auth.Ability[models.User] {
	return ValidateDocumentRequirement(req)
}
