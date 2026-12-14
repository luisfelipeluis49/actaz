package models

import (
	"time"

	"go.laravel.com/date"
)

// DjenTribunal is a tribunal in DJEN's list and the date it last sent a batch
// (#90). Global reference data (ADR 0016): firms only read it, the freshness job
// writes it.
type DjenTribunal struct {
	ID         int64      `json:"id"`
	Acronym    string     `json:"acronym"`
	Name       string     `json:"name"`
	State      *string    `json:"state"`
	LastSentOn *date.Date `json:"last_sent_on"`
	CheckedAt  time.Time  `json:"checked_at"`
	CreatedAt  time.Time  `json:"created_at"`
	UpdatedAt  time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (DjenTribunal) TableName() string { return "djen_tribunals" }
