package agenda

import "context"

// clauses accumulates the AND-ed conditions and arguments of a raw query.
type clauses struct {
	sql  []string
	args []any
}

func (c *clauses) add(sql string, args ...any) {
	c.sql = append(c.sql, "("+sql+")")
	c.args = append(c.args, args...)
}

func (c *clauses) where() string {
	out := ""
	for i, part := range c.sql {
		if i > 0 {
			out += " AND "
		}
		out += part
	}

	return out
}

// caseEvents starts the conditions every case-bound item shares: the firm, the
// viewer's visible cases and the assignee and case filters.
func caseEvents(ctx context.Context, s Scope, assigneeColumn string) *clauses {
	c := &clauses{}
	c.add("firm_id = ?", s.Viewer.FirmID)
	sql, args := s.RequiredCaseClause(ctx, "legal_case_id")
	c.add(sql, args...)
	if s.AssigneeID != nil {
		c.add(assigneeColumn+" = ?", *s.AssigneeID)
	}
	if s.LegalCaseID != nil {
		c.add("legal_case_id = ?", *s.LegalCaseID)
	}

	return c
}

// allowsCaseEvents: deadlines, hearings and examinations belong to cases, so
// they show only in the Jurídico area and only to users who may view cases.
func allowsCaseEvents(s Scope) bool {
	return s.Viewer.CanViewCases && (s.Area == "" || s.Area == "law")
}
