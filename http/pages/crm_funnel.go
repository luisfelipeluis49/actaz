package pages

import (
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
)

// FunnelCard is one opportunity card on the Kanban board.
type FunnelCard struct {
	ID                            int64      `json:"id" db:"id"`
	ContactID                     int64      `json:"contact_id" db:"contact_id"`
	ContactName                   string     `json:"contact_name" db:"contact_name"`
	Title                         string     `json:"title" db:"title"`
	StageID                       int64      `json:"stage_id" db:"stage_id"`
	PracticeArea                  string     `json:"practice_area" db:"practice_area"`
	AssistantMembershipID         *int64     `json:"assistant_membership_id" db:"assistant_membership_id"`
	ResponsibleMemberID           *int64     `json:"responsible_member_id" db:"responsible_member_id"`
	ResponsibleName               *string    `json:"responsible_name" db:"responsible_name"`
	AgeDays                       int        `json:"age_days" db:"age_days"`
	NextFollowUpOn                *date.Date `json:"next_follow_up_on" db:"next_follow_up_on"`
	FollowUpDue                   bool       `json:"follow_up_due" db:"follow_up_due"`
	RequiredChecklistPendingCount int64      `json:"required_checklist_pending_count" db:"required_checklist_pending_count"`
}

// OlderOutcomes counts outcomes older than recent_outcome_days per stage/area/member.
type OlderOutcomes struct {
	StageID             int64  `json:"stage_id" db:"stage_id"`
	PracticeArea        string `json:"practice_area" db:"practice_area"`
	ResponsibleMemberID *int64 `json:"responsible_member_id" db:"responsible_member_id"`
	Count               int64  `json:"count" db:"count"`
}

// Funnel is the props of `Erp/Crm/Funnel`.
type Funnel struct {
	Firm                      models.Firm                `json:"firm"`
	Stages                    []models.FunnelStage       `json:"stages"`
	Opportunities             []FunnelCard               `json:"opportunities"`
	OlderOutcomes             []OlderOutcomes            `json:"older_outcomes"`
	RecentOutcomeDays         int                        `json:"recent_outcome_days"`
	Members                   []crmfunnel.EligibleMember `json:"members"`
	CanManageConflicts        bool                       `json:"can_manage_conflicts"`
	CanMove                   bool                       `json:"can_move"`
	AssistantMemberID         int64                      `json:"assistant_member_id"`
	CanPerformLegalTriage     bool                       `json:"can_perform_legal_triage"`
	CanManageStages           bool                       `json:"can_manage_stages"`
	CanManageProposalSettings bool                       `json:"can_manage_proposal_settings"`
}

// Component is the page file under resources/js/pages.
func (Funnel) Component() string { return "Erp/Crm/Funnel" }

// ChecklistTemplateRow is one template on Erp/Crm/ChecklistTemplates.
type ChecklistTemplateRow struct {
	ID           int64                                   `json:"id" db:"id"`
	Name         string                                  `json:"name" db:"name"`
	PracticeArea *string                                 `json:"practice_area" db:"practice_area"`
	Items        db.JSON[[]models.ChecklistTemplateItem] `json:"items" db:"items"`
}

// ChecklistTemplates is the props of `Erp/Crm/ChecklistTemplates`.
type ChecklistTemplates struct {
	Firm      models.Firm            `json:"firm"`
	Templates []ChecklistTemplateRow `json:"templates"`
}

// Component is the page file under resources/js/pages.
func (ChecklistTemplates) Component() string { return "Erp/Crm/ChecklistTemplates" }
