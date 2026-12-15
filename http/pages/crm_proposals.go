package pages

import (
	"go.laravel.com/date"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services/crmproposals"
)

// ProposalSummary is one version row on the opportunity proposals list.
type ProposalSummary struct {
	ID         int64      `db:"id" json:"id"`
	SeriesID   *int64     `db:"series_id" json:"series_id"`
	Version    int32      `db:"version" json:"version"`
	Status     string     `db:"status" json:"status"`
	ValidUntil *date.Date `db:"valid_until" json:"valid_until"`
}

// ProposalTemplateChoice is a selectable template option on Proposals/Index.
type ProposalTemplateChoice struct {
	ID   int64  `db:"id" json:"id"`
	Name string `db:"name" json:"name"`
}

// ProposalTemplateView is one template row on Proposals/Templates.
type ProposalTemplateView struct {
	ID           int64                      `json:"id"`
	Name         string                     `json:"name"`
	PracticeArea *string                    `json:"practice_area"`
	Terms        crmproposals.ProposalTerms `json:"terms"`
}

// ProposalsIndex is the props of `Erp/Crm/Proposals/Index`.
type ProposalsIndex struct {
	Firm              models.Firm                  `json:"firm"`
	Opportunity       models.Opportunity           `json:"opportunity"`
	Templates         []ProposalTemplateChoice     `json:"templates"`
	Versions          []ProposalSummary            `json:"versions"`
	CanManage         bool                         `json:"can_manage"`
	DefaultUF         *string                      `json:"default_uf"`
	Minimums          []models.SeccionalFeeMinimum `json:"minimums"`
	States            []string                     `json:"states"`
	CanManageSettings bool                         `json:"can_manage_settings"`
}

// Component is the page file under resources/js/pages.
func (ProposalsIndex) Component() string { return "Erp/Crm/Proposals/Index" }

// ProposalsShow is the props of `Erp/Crm/Proposals/Show`.
type ProposalsShow struct {
	Firm             models.Firm                `json:"firm"`
	Opportunity      models.Opportunity         `json:"opportunity"`
	Proposal         models.Proposal            `json:"proposal"`
	Terms            crmproposals.ProposalTerms `json:"terms"`
	Parties          any                        `json:"parties"`
	ContractualCents any                        `json:"contractual_cents"`
	Audit            *map[string]any            `json:"audit"`
	CanManage        bool                       `json:"can_manage"`
	CanRevise        bool                       `json:"can_revise"`
}

// Component is the page file under resources/js/pages.
func (ProposalsShow) Component() string { return "Erp/Crm/Proposals/Show" }

// ProposalsEdit is the props of `Erp/Crm/Proposals/Edit`.
type ProposalsEdit struct {
	Firm        models.Firm                  `json:"firm"`
	Opportunity models.Opportunity           `json:"opportunity"`
	Proposal    models.Proposal              `json:"proposal"`
	Terms       crmproposals.ProposalTerms   `json:"terms"`
	Review      crmproposals.Review          `json:"review"`
	Digest      string                       `json:"digest"`
	DefaultUF   *string                      `json:"default_uf"`
	Minimums    []models.SeccionalFeeMinimum `json:"minimums"`
	States      []string                     `json:"states"`
}

// Component is the page file under resources/js/pages.
func (ProposalsEdit) Component() string { return "Erp/Crm/Proposals/Edit" }

// ProposalsPrint is the props of `Erp/Crm/Proposals/Print`.
type ProposalsPrint struct {
	OpportunityID    int64                      `json:"opportunity_id"`
	Proposal         models.Proposal            `json:"proposal"`
	Terms            crmproposals.ProposalTerms `json:"terms"`
	Parties          any                        `json:"parties"`
	ContractualCents any                        `json:"contractual_cents"`
}

// Component is the page file under resources/js/pages.
func (ProposalsPrint) Component() string { return "Erp/Crm/Proposals/Print" }

// ProposalsTemplates is the props of `Erp/Crm/Proposals/Templates`.
type ProposalsTemplates struct {
	Firm         models.Firm                `json:"firm"`
	Templates    []ProposalTemplateView     `json:"templates"`
	DefaultTerms crmproposals.ProposalTerms `json:"default_terms"`
}

// Component is the page file under resources/js/pages.
func (ProposalsTemplates) Component() string { return "Erp/Crm/Proposals/Templates" }

// ProposalsMinimums is the props of `Erp/Crm/Proposals/Minimums`.
type ProposalsMinimums struct {
	Firm      models.Firm                  `json:"firm"`
	Minimums  []models.SeccionalFeeMinimum `json:"minimums"`
	States    []string                     `json:"states"`
	DefaultUF *string                      `json:"default_uf"`
}

// Component is the page file under resources/js/pages.
func (ProposalsMinimums) Component() string { return "Erp/Crm/Proposals/Minimums" }
