package pages

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/jurimetrics"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// JurimetricsFilters echoes the page's query: months as AAAA-MM, the member and the case.
type JurimetricsFilters struct {
	De          string `json:"de"`
	Ate         string `json:"ate"`
	Responsavel *int64 `json:"responsavel"`
	Processo    *int64 `json:"processo"`
}

// OpenCase is an open case offered in the estimate picker. The title is the
// stored column, which is the neutral placeholder for a sealed case: the real
// sealed text is never read here.
type OpenCase struct {
	ID           int64   `json:"id"`
	Title        string  `json:"title"`
	PracticeArea *string `json:"practice_area"`
	Court        *string `json:"court"`
}

// EstimateView is the estimate for one open case. A nil Estimate means
// "amostra insuficiente": no figure of any kind is sent.
type EstimateView struct {
	CaseID   int64                 `json:"case_id"`
	Estimate *jurimetrics.Estimate `json:"estimate"`
}

// Jurimetrics is the props of `Erp/Law/Jurimetria/Index`.
type Jurimetrics struct {
	Firm      models.Firm          `json:"firm"`
	Filters   JurimetricsFilters   `json:"filters"`
	Members   []team.MemberOption  `json:"members"`
	Overview  jurimetrics.Overview `json:"overview"`
	OpenCases []OpenCase           `json:"open_cases"`
	Estimate  *EstimateView        `json:"estimate"`
	MinCell   int64                `json:"min_cell"`
	MinSample int64                `json:"min_sample"`
}

// Component is the page file under resources/js/pages.
func (Jurimetrics) Component() string { return "Erp/Law/Jurimetria/Index" }
