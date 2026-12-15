package pages

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
)

// CaptureFilters is the filter state echoed to Erp/Crm/Capture.
type CaptureFilters struct {
	Canal     *string `json:"canal"`
	Status    *string `json:"status"`
	Atribuido *string `json:"atribuido"`
	Duplicado bool    `json:"duplicado"`
	Resposta  bool    `json:"resposta"`
}

// Capture is the props of `Erp/Crm/Capture`.
type Capture struct {
	Firm      models.Firm                   `json:"firm"`
	Entries   []crmcapture.InboxItem        `json:"entries"`
	Members   []crmcapture.FirmMemberOption `json:"members"`
	CanManage bool                          `json:"can_manage"`
	Filters   CaptureFilters                `json:"filters"`
}

// Component is the page file under resources/js/pages.
func (Capture) Component() string { return "Erp/Crm/Capture" }
