package models

import (
	"time"

	"go.laravel.com/db"
)

// ChecklistTemplateItem is one entry inside an intake checklist template's JSON array.
type ChecklistTemplateItem struct {
	Label    string `json:"label"`
	Required bool   `json:"required"`
	Kind     string `json:"kind"`
}

// IntakeChecklistTemplate is a firm-scoped template copied onto an opportunity.
type IntakeChecklistTemplate struct {
	ID           int64                            `json:"id"`
	FirmID       int64                            `json:"-"`
	Name         string                           `json:"name"`
	PracticeArea *string                          `json:"practice_area"`
	Items        db.JSON[[]ChecklistTemplateItem] `json:"items"`
	SeedKey      *string                          `json:"-"`
}

// TableName is the real table name.
func (IntakeChecklistTemplate) TableName() string { return "intake_checklist_templates" }

// IntakeChecklist is a checklist snapshot applied to an opportunity.
type IntakeChecklist struct {
	ID            int64  `json:"id"`
	FirmID        int64  `json:"firm_id"`
	ContactID     int64  `json:"contact_id"`
	OpportunityID int64  `json:"opportunity_id"`
	TemplateID    int64  `json:"template_id"`
	Name          string `json:"name"`
}

// TableName is the real table name.
func (IntakeChecklist) TableName() string { return "intake_checklists" }

// IntakeChecklistItem is one item of an applied intake checklist.
type IntakeChecklistItem struct {
	ID             int64     `json:"id"`
	FirmID         int64     `json:"firm_id"`
	ChecklistID    int64     `json:"checklist_id"`
	Position       int       `json:"position"`
	Label          string    `json:"label"`
	Required       bool      `json:"required"`
	Kind           string    `json:"kind"`
	Status         string    `json:"status" db:",default"`
	WaiverReason   *string   `json:"waiver_reason"`
	StatusMemberID int64     `json:"status_member_id"`
	StatusAt       time.Time `json:"status_at" db:",default"`
}

// TableName is the real table name.
func (IntakeChecklistItem) TableName() string { return "intake_checklist_items" }
