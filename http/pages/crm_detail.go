package pages

import (
	"time"

	"go.laravel.com/pagination"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
)

// ContactConsentView is the current state of one LGPD consent purpose on ContactDetail.
type ContactConsentView struct {
	Purpose   string     `json:"purpose"`
	Status    string     `json:"status"`
	RevokedAt *time.Time `json:"revoked_at"`
}

// ContactDetail is the props of `Erp/Crm/ContactDetail`.
type ContactDetail struct {
	Firm                 models.Firm                                 `json:"firm"`
	Contact              models.Contact                              `json:"contact"`
	PortalAccess         *models.PortalAccess                        `json:"portal_access"`
	CanManagePortal      bool                                        `json:"can_manage_portal"`
	Subject              *string                                     `json:"subject"`
	Description          *string                                     `json:"description"`
	Consents             []ContactConsentView                        `json:"consents"`
	CanRevoke            bool                                        `json:"can_revoke"`
	CanErase             bool                                        `json:"can_erase"`
	RetentionDue         *crmretention.Due                           `json:"retention_due"`
	Interactions         *pagination.SimplePaginator[map[string]any] `json:"interactions"`
	CanLogInteractions   bool                                        `json:"can_log_interactions"`
	LegalInteractions    bool                                        `json:"legal_interactions"`
	IsSupervised         bool                                        `json:"is_supervised"`
	AssistedIDs          []int64                                     `json:"assisted_ids"`
	AssistantManagerID   int64                                       `json:"assistant_manager_id"`
	AssistantOptions     *[]crmfunnel.AssistantOption                `json:"assistant_options"`
	Opportunities        []crmfunnel.ContactOpportunity              `json:"opportunities"`
	OpportunityMembers   []crmfunnel.EligibleMember                  `json:"opportunity_members"`
	CanManageConflicts   bool                                        `json:"can_manage_conflicts"`
	CanEditOpportunities bool                                        `json:"can_edit_opportunities"`
	FollowUps            []crmfunnel.FollowUpRow                     `json:"follow_ups"`
	Checklists           []crmfunnel.ContactChecklist                `json:"checklists"`
	ChecklistTemplates   []crmfunnel.ChecklistTemplateOption         `json:"checklist_templates"`
}

// Component is the page file under resources/js/pages.
func (ContactDetail) Component() string { return "Erp/Crm/ContactDetail" }
