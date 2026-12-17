package finance

import "context"

// SettlementEvent describes a title settlement that was just booked.
type SettlementEvent struct {
	FirmID            int64
	TitleID           int64
	SettlementID      int64
	PrincipalCents    int64
	PaidOn            string
	MembershipID      int64
	ActorID           int64
	Source            string
	OpposingExpenseID *int64
}

// ReversalEvent describes a title settlement that was just reversed.
type ReversalEvent struct {
	FirmID       int64
	TitleID      int64
	ReversedOn   string
	MembershipID int64
	ActorID      int64
}

// TitleHooks lets the expense, case-fee and payment modules take part in a title's lifecycle inside the same
// transaction without finance importing them. Register them once while the application boots.
type TitleHooks struct {
	// BeforeSettle runs after the title row is locked and before any money moves.
	BeforeSettle func(ctx context.Context, firmID, titleID int64) error
	// AfterSettle runs after the settlement row exists.
	AfterSettle func(ctx context.Context, event SettlementEvent) error
	// AfterFullSettlement runs when the settlement paid the title in full.
	AfterFullSettlement func(ctx context.Context, firmID, titleID int64) error
	// AfterReversal runs after a settlement was reversed.
	AfterReversal func(ctx context.Context, event ReversalEvent) error
	// AfterCancel runs after a title was cancelled.
	AfterCancel func(ctx context.Context, firmID, titleID int64) error
}

var registered []TitleHooks

// RegisterTitleHooks adds lifecycle callbacks. Call it from bootstrap only: the list is read without a lock.
func RegisterTitleHooks(h TitleHooks) { registered = append(registered, h) }

func runBeforeSettle(ctx context.Context, firmID, titleID int64) error {
	for _, h := range registered {
		if h.BeforeSettle != nil {
			if err := h.BeforeSettle(ctx, firmID, titleID); err != nil {
				return err
			}
		}
	}

	return nil
}

func runAfterSettle(ctx context.Context, event SettlementEvent) error {
	for _, h := range registered {
		if h.AfterSettle != nil {
			if err := h.AfterSettle(ctx, event); err != nil {
				return err
			}
		}
	}

	return nil
}

func runAfterFull(ctx context.Context, firmID, titleID int64) error {
	for _, h := range registered {
		if h.AfterFullSettlement != nil {
			if err := h.AfterFullSettlement(ctx, firmID, titleID); err != nil {
				return err
			}
		}
	}

	return nil
}

func runAfterReversal(ctx context.Context, event ReversalEvent) error {
	for _, h := range registered {
		if h.AfterReversal != nil {
			if err := h.AfterReversal(ctx, event); err != nil {
				return err
			}
		}
	}

	return nil
}

func runAfterCancel(ctx context.Context, firmID, titleID int64) error {
	for _, h := range registered {
		if h.AfterCancel != nil {
			if err := h.AfterCancel(ctx, firmID, titleID); err != nil {
				return err
			}
		}
	}

	return nil
}
