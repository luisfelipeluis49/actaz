package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys of the Vault (Cofre) module.
const (
	PermissionVaultView           = "law.vault.view"
	PermissionVaultManage         = "law.vault.manage"
	PermissionVaultLifecycle      = "documentos.gerir_ciclo"
	PermissionVaultDispose        = "documentos.descartar"
	PermissionConfidentialViewAll = "confidencial.ver_todos"
)

// ViewVaultDocuments checks `law.vault.view` in the current firm.
func ViewVaultDocuments() auth.Ability[models.User] { return holds(PermissionVaultView) }

// AccessVaultDocuments checks `law.vault.view` or `law.vault.manage` in the current firm.
func AccessVaultDocuments() auth.Ability[models.User] {
	return holds(PermissionVaultView, PermissionVaultManage)
}

// UploadVaultDocument checks `law.vault.manage` in the current firm.
func UploadVaultDocument() auth.Ability[models.User] { return holds(PermissionVaultManage) }

// DeleteVaultDocument checks `law.vault.manage` on an active document in the current firm.
func DeleteVaultDocument(doc *models.VaultDocument) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !inCurrentFirm(ctx, doc.FirmID) {
			return auth.DenyAsNotFound()
		}

		return auth.Allow(doc.DeletedAt == nil && tenancy.Can(ctx, PermissionVaultManage))
	}
}

// ManageVaultLifecycle checks `documentos.gerir_ciclo` in the current firm.
func ManageVaultLifecycle() auth.Ability[models.User] { return holds(PermissionVaultLifecycle) }

// DisposeVaultDocuments checks `documentos.descartar` in the current firm.
func DisposeVaultDocuments() auth.Ability[models.User] { return holds(PermissionVaultDispose) }
