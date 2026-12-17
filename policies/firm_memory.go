package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Permission keys of the firm memory (ADR 0049).
const (
	PermissionMemoryView   = "law.memory.view"
	PermissionMemoryManage = "law.memory.manage"
)

// ViewFirmMemories lists and searches memories: `law.memory.view`.
func ViewFirmMemories() auth.Ability[models.User] { return holds(PermissionMemoryView) }

// CreateFirmMemory adds a memory: `law.memory.manage`.
func CreateFirmMemory() auth.Ability[models.User] { return holds(PermissionMemoryManage) }

// ManageFirmMemory edits, deletes or approves one entry: `law.memory.manage`
// on an entry the member may see (another member's personal entry is a 404).
func ManageFirmMemory(memory *models.FirmMemory) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, memory.FirmID) || !memory.IsVisibleTo(user.ID) {
			return auth.DenyAsNotFound()
		}

		return auth.Allow(tenancy.Can(ctx, PermissionMemoryManage))
	}
}
