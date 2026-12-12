package models

import (
	"time"

	"go.laravel.com/date"
)

// ExaminationStatuses are the values a form accepts.
var ExaminationStatuses = []string{"appointed", "scheduled", "report_filed", "concluded"}

// ExpertExamination is a court-ordered perícia (Arts. 464–480 CPC).
type ExpertExamination struct {
	ID                   int64      `json:"id"`
	FirmID               int64      `json:"firm_id"`
	LegalCaseID          int64      `json:"legal_case_id"`
	ResponsibleUserID    *int64     `json:"responsible_user_id"`
	CreatedByID          *int64     `json:"created_by_id"`
	ExpertName           string     `json:"expert_name"`
	Specialty            *string    `json:"specialty"`
	AppointmentOrderDate *date.Date `json:"appointment_order_date"`
	ExaminationAt        *time.Time `json:"examination_at"`
	ExaminationPlace     *string    `json:"examination_place"`
	ReportDueOn          *date.Date `json:"report_due_on"`
	AssistantExpertName  *string    `json:"assistant_expert_name"`
	FeeCents             *int64     `json:"fee_cents"`
	Currency             string     `json:"currency" db:",default"`
	Status               string     `json:"status" db:",default"`
	Notes                *string    `json:"notes"`
	CreatedAt            time.Time  `json:"created_at"`
	UpdatedAt            time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (ExpertExamination) TableName() string { return "expert_examinations" }

// ExaminationRule is a deadline a lawyer may derive from an examination: only
// the fixed parts live here, the engine computes the dates from the intimation
// the user confirms.
type ExaminationRule struct {
	Code         string `json:"code"`
	Title        string `json:"title"`
	LegalBasis   string `json:"legal_basis"`
	TriggerEvent string `json:"trigger_event"`
	Length       int    `json:"length"`
}

// ExaminationRules are Art. 465 §1º and Art. 477 §1º CPC, both 15 business days.
var ExaminationRules = []ExaminationRule{
	{"art_465_1", "Quesitos, assistente técnico e impedimento/suspeição do perito", "Art. 465 §1º CPC", "intimação do despacho de nomeação do perito", 15},
	{"art_477_1", "Manifestação sobre o laudo pericial e parecer do assistente técnico", "Art. 477 §1º CPC", "intimação para manifestação sobre o laudo", 15},
}

// ExaminationRuleFor finds a rule by its code.
func ExaminationRuleFor(code string) (ExaminationRule, bool) {
	for _, rule := range ExaminationRules {
		if rule.Code == code {
			return rule, true
		}
	}

	return ExaminationRule{}, false
}
