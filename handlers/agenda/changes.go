package agenda

import (
	"github.com/luisfelipeluis49/actaz/models"
)

// changedFields names the task columns a form would change, in form order.
// It is always a list (never null) so the audit entry reads `[]` for no change.
func changedFields(t models.Task, f TaskForm) []string {
	checks := []struct {
		name    string
		changed bool
	}{
		{"title", t.Title != f.Title},
		{"description", !equalPtr(t.Description, f.Description)},
		{"area", t.Area != f.Area},
		{"priority", t.Priority != f.Priority},
		{"assignee_id", !equalPtr(t.AssigneeID, f.AssigneeID)},
		{"due_on", !equalPtr(t.DueOn, f.DueOn)},
		{"legal_case_id", !equalPtr(t.LegalCaseID, f.LegalCaseID)},
	}

	return names(checks)
}

func names(checks []struct {
	name    string
	changed bool
}) []string {
	fields := []string{}
	for _, c := range checks {
		if c.changed {
			fields = append(fields, c.name)
		}
	}

	return fields
}

func equalPtr[T comparable](a, b *T) bool {
	if a == nil || b == nil {
		return a == b
	}

	return *a == *b
}
