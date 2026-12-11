package legalcase

import (
	"context"
	"sync"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// PortalHook is another module's reaction to a case's client portal being
// switched off (its deadlines, publications and document requests stop being
// shown to the client). The owning module registers it at start-up.
type PortalHook func(ctx context.Context, firmID, caseID int64) error

var (
	portalMu    sync.Mutex
	portalHooks []PortalHook
)

// OnPortalReset registers a hook that runs inside the transaction that resets a
// case's portal.
func OnPortalReset(h PortalHook) {
	portalMu.Lock()
	defer portalMu.Unlock()

	portalHooks = append(portalHooks, h)
}

// ResetPortal switches the client portal off for the case and clears its status
// summary. A case whose client changed must not keep the previous client's
// portal.
func ResetPortal(ctx context.Context, c *models.LegalCase) error {
	_, err := db.Exec(ctx, `UPDATE legal_cases SET portal_enabled = false, portal_status_summary_encrypted = NULL
		WHERE firm_id = ? AND id = ?`, c.FirmID, c.ID)
	if err != nil {
		return err
	}
	c.PortalEnabled, c.PortalStatusSummary = false, nil
	portalMu.Lock()
	registered := append([]PortalHook(nil), portalHooks...)
	portalMu.Unlock()
	for _, h := range registered {
		if err := h(ctx, c.FirmID, c.ID); err != nil {
			return err
		}
	}

	return nil
}
