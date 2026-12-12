package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
)

// ViewCalendar opens the court calendar and its suggestions inbox:
// `law.calendar.view`.
func ViewCalendar() auth.Ability[models.User] { return holds(models.PermissionCalendarView) }

// ManageCalendar creates entries for the firm: `law.calendar.manage`.
func ManageCalendar() auth.Ability[models.User] { return holds(models.PermissionCalendarManage) }

// UpdateEntry revises or revokes an entry. Only the owning firm's current
// revisions qualify: global reference data is read-only for firms.
func UpdateEntry(e *models.CalendarEntry) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if e.IsGlobal() || !e.IsCurrent {
			return auth.Allow(false)
		}

		return ManageCalendar()(ctx, user)
	}
}

// ReviewSuggestion approves or rejects a current suggestion for the member's
// own firm.
func ReviewSuggestion(e *models.CalendarEntry) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if !e.IsCurrent || e.Status != models.EntrySuggested {
			return auth.Allow(false)
		}

		return ManageCalendar()(ctx, user)
	}
}

// ViewReviews lists the proposals after a calendar change: `law.cases.view`.
func ViewReviews() auth.Ability[models.User] { return holds(PermissionCasesView) }

// ResolveReview accepts or dismisses a pending proposal: `law.cases.manage`.
func ResolveReview(rv *models.DeadlineReview) auth.Ability[models.User] {
	return func(ctx context.Context, user *models.User) error {
		if rv.Status != models.ReviewPending {
			return auth.Allow(false)
		}

		return holds(PermissionCasesManage)(ctx, user)
	}
}
