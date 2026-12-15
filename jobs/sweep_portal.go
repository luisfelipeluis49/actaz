package jobs

import (
	"context"

	"github.com/luisfelipeluis49/actaz/services/portal"
)

// SweepPortal purges expired client-portal tokens, sessions, and 5-year-old audit logs.
type SweepPortal struct{}

// JobName identifies the job in the queue registry.
func (SweepPortal) JobName() string { return "portal.sweep" }

// Handle runs the portal retention sweep.
func (SweepPortal) Handle(ctx context.Context) error {
	_, _, _, err := portal.SweepExpired(ctx)
	return err
}
