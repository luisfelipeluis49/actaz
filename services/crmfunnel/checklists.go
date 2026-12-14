package crmfunnel

import (
	"context"

	"go.laravel.com/db"
)

// ChecklistItemView is one item inside ContactChecklist.Items.
type ChecklistItemView struct {
	ID           int64   `json:"id"`
	Label        string  `json:"label"`
	Required     bool    `json:"required"`
	Kind         string  `json:"kind"`
	Status       string  `json:"status"`
	WaiverReason *string `json:"waiver_reason"`
	StatusAt     string  `json:"status_at"`
	StatusBy     string  `json:"status_by"`
}

// ContactChecklist is one checklist applied to a contact's opportunity.
type ContactChecklist struct {
	ID            int64                        `json:"id" db:"id"`
	OpportunityID int64                        `json:"opportunity_id" db:"opportunity_id"`
	Name          string                       `json:"name" db:"name"`
	Items         db.JSON[[]ChecklistItemView] `json:"items" db:"items"`
}

// ChecklistTemplateOption is a selectable template in the contact detail view.
type ChecklistTemplateOption struct {
	ID           int64   `json:"id" db:"id"`
	Name         string  `json:"name" db:"name"`
	PracticeArea *string `json:"practice_area" db:"practice_area"`
}

// ChecklistTemplateOptions lists the firm's checklist templates for selection.
func ChecklistTemplateOptions(ctx context.Context, firmID int64) ([]ChecklistTemplateOption, error) {
	rows, err := db.Select[ChecklistTemplateOption](ctx, `SELECT id, name, practice_area
		FROM intake_checklist_templates WHERE firm_id = ? ORDER BY name, id`, firmID)
	if rows == nil {
		rows = []ChecklistTemplateOption{}
	}

	return rows, err
}

// ContactChecklists lists all applied intake checklists for a contact.
func ContactChecklists(ctx context.Context, firmID, contactID int64) ([]ContactChecklist, error) {
	rows, err := db.Select[ContactChecklist](ctx, `SELECT checklist.id, checklist.opportunity_id, checklist.name,
		jsonb_agg(jsonb_build_object(
			'id', item.id, 'label', item.label, 'required', item.required, 'kind', item.kind,
			'status', item.status, 'waiver_reason', item.waiver_reason,
			'status_at', item.status_at, 'status_by', users.name
		) ORDER BY item.position) AS items
		FROM intake_checklists AS checklist
		JOIN intake_checklist_items AS item ON item.firm_id = checklist.firm_id AND item.checklist_id = checklist.id
		JOIN firm_user AS member ON member.firm_id = item.firm_id AND member.id = item.status_member_id
		JOIN users ON users.id = member.user_id
		WHERE checklist.firm_id = ? AND checklist.contact_id = ?
		GROUP BY checklist.id
		ORDER BY checklist.id`, firmID, contactID)
	if rows == nil {
		rows = []ContactChecklist{}
	}

	return rows, err
}
