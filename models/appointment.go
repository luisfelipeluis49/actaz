package models

import "time"

// Appointment is a calendar commitment (meeting, call, visit) on the shared
// agenda. Start and end are stored in UTC; the agenda shows them in São Paulo.
type Appointment struct {
	ID                int64     `json:"id"`
	FirmID            int64     `json:"firm_id"`
	LegalCaseID       *int64    `json:"legal_case_id"`
	ResponsibleUserID *int64    `json:"responsible_user_id"`
	CreatedByID       *int64    `json:"created_by_id"`
	Area              string    `json:"area"`
	Title             string    `json:"title"`
	StartsAt          time.Time `json:"starts_at"`
	EndsAt            time.Time `json:"ends_at"`
	AllDay            bool      `json:"all_day" db:",default"`
	Location          *string   `json:"location"`
	Notes             *string   `json:"notes"`
	CreatedAt         time.Time `json:"created_at"`
	UpdatedAt         time.Time `json:"updated_at"`
}

// TableName is the plural table's real name.
func (Appointment) TableName() string { return "appointments" }
