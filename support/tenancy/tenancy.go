// Package tenancy resolves the firm a request acts for and scopes queries to
// it. Every tenant-owned query filters by firm_id (AGENTS.md section 5).
package tenancy

import (
	"context"

	"github.com/luisfelipeluis49/actaz/models"
)

type contextKey struct{}

// Member is the signed-in user's active membership in the firm the request
// acts for, with the permission keys of the membership's profile.
type Member struct {
	Firm        models.Firm
	Membership  models.FirmUser
	Profile     models.Profile
	Permissions []string
}

// With returns a context that carries member.
func With(ctx context.Context, member *Member) context.Context {
	return context.WithValue(ctx, contextKey{}, member)
}

// From returns the member the request acts as, or nil for a guest or a user
// without an active membership.
func From(ctx context.Context) *Member {
	member, _ := ctx.Value(contextKey{}).(*Member)

	return member
}

// CurrentFirm returns the firm the request acts for, or nil.
func CurrentFirm(ctx context.Context) *models.Firm {
	if member := From(ctx); member != nil {
		return &member.Firm
	}

	return nil
}

// FirmID is the ID of the firm the request acts for. With no firm in ctx it is
// 0, which matches no row, so a missing tenant never widens a query: every
// firm_id filter and comparison goes through this one fail-closed value.
func FirmID(ctx context.Context) int64 {
	if firm := CurrentFirm(ctx); firm != nil {
		return firm.ID
	}

	return 0
}

// Can reports whether the member's profile holds at least one of keys.
func (m *Member) Can(keys ...string) bool {
	for _, key := range keys {
		for _, have := range m.Permissions {
			if have == key {
				return true
			}
		}
	}

	return false
}

// Can reports whether the request's member holds at least one of keys.
func Can(ctx context.Context, keys ...string) bool {
	member := From(ctx)

	return member != nil && member.Can(keys...)
}
