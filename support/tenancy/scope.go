package tenancy

import (
	"context"

	"go.laravel.com/model"
)

// InFirm scopes a query to one firm. Apply it to every ID-based lookup of a
// tenant-owned model, before the ID is matched:
//
//	model.Query[models.FirmUser]().Scope(tenancy.InFirm[models.FirmUser](firmID)).FromRoute(r, "member_id")
//
// A record of another firm then does not exist for the query, so the lookup
// answers 404, the same as for an ID that was never used.
func InFirm[T any](firmID int64) func(*model.Builder[T]) *model.Builder[T] {
	return func(q *model.Builder[T]) *model.Builder[T] {
		return q.WhereEq("firm_id", firmID)
	}
}

// InCurrentFirm is InFirm for the firm the request acts for. With no firm in
// ctx it matches nothing, so a missing tenant never widens a query.
func InCurrentFirm[T any](ctx context.Context) func(*model.Builder[T]) *model.Builder[T] {
	firm := CurrentFirm(ctx)
	if firm == nil {
		return func(q *model.Builder[T]) *model.Builder[T] { return q.WhereEq("firm_id", 0) }
	}

	return InFirm[T](firm.ID)
}
