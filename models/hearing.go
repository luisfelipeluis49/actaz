package models

import "time"

// Hearing types, modes and statuses (Arts. 334, 358 ff. and 937 CPC).
const (
	HearingConciliation = "conciliation"
	HearingInstruction  = "instruction"
	HearingOralArgument = "oral_argument"
	HearingOther        = "other"

	HearingCancelled = "cancelled"
)

// HearingTypes, HearingModes and HearingStatuses are the values a form accepts.
var (
	HearingTypes    = []string{HearingConciliation, HearingInstruction, HearingOralArgument, HearingOther}
	HearingModes    = []string{"in_person", "virtual", "hybrid"}
	HearingStatuses = []string{"scheduled", "held", "postponed", HearingCancelled}
)

// Hearing is an audiência of a case, stored in UTC and shown in São Paulo time.
type Hearing struct {
	ID                int64      `json:"id"`
	FirmID            int64      `json:"firm_id"`
	LegalCaseID       int64      `json:"legal_case_id"`
	ResponsibleUserID *int64     `json:"responsible_user_id"`
	CreatedByID       *int64     `json:"created_by_id"`
	HearingType       string     `json:"hearing_type"`
	StartsAt          time.Time  `json:"starts_at"`
	EndsAt            *time.Time `json:"ends_at"`
	Mode              string     `json:"mode"`
	Location          *string    `json:"location"`
	Link              *string    `json:"link"`
	Status            string     `json:"status" db:",default"`
	OutcomeNotes      *string    `json:"outcome_notes"`
	CreatedAt         time.Time  `json:"created_at"`
	UpdatedAt         time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (Hearing) TableName() string { return "hearings" }

// HearingTypeLabel is the pt-BR title the agenda shows for a hearing type.
func HearingTypeLabel(hearingType string) string {
	switch hearingType {
	case HearingConciliation:
		return "Audiência de conciliação/mediação"
	case HearingInstruction:
		return "Audiência de instrução e julgamento"
	case HearingOralArgument:
		return "Sustentação oral"
	}

	return "Audiência"
}

// HearingRule is a deadline counted backwards from a hearing (#103, F4): the
// rule fixes the length and the citation, the engine counts the days.
type HearingRule struct {
	Code        string `json:"code"`
	Title       string `json:"title"`
	LegalBasis  string `json:"legal_basis"`
	Actor       string `json:"actor"`
	HearingType string `json:"hearing_type"`
	Length      int    `json:"length"`
}

// HearingRules are the four statutory deadlines counted back from a hearing.
var HearingRules = []HearingRule{
	{"art_334_5", "Réu: petição de desinteresse na autocomposição", "Art. 334 §5º CPC", "réu", HearingConciliation, 10},
	{"art_477_caput", "Perito: protocolo do laudo", "Art. 477, caput, CPC", "perito", HearingInstruction, 20},
	{"art_477_4", "Intimação do perito ou assistente técnico para esclarecimentos", "Art. 477 §4º CPC", "perito ou assistente técnico (intimação)", HearingInstruction, 10},
	{"art_455_1", "Advogado: juntar a carta de intimação da testemunha e o AR", "Art. 455 §1º CPC", "advogado da parte", HearingInstruction, 3},
}

// HearingRuleFor finds a rule by its code.
func HearingRuleFor(code string) (HearingRule, bool) {
	for _, rule := range HearingRules {
		if rule.Code == code {
			return rule, true
		}
	}

	return HearingRule{}, false
}
