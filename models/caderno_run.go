package models

import (
	"time"

	"go.laravel.com/date"
)

// Caderno reconciliation run statuses (#89, ADR 0016 decision 3).
const (
	CadernoRunOK           = "ok"
	CadernoRunEmpty        = "empty"
	CadernoRunHashMismatch = "hash_mismatch"
	CadernoRunFailed       = "failed"
)

// CadernoRun is an audit row of one caderno reconciliation for one firm (#89).
// Counts only; never stores URLs or third-party content.
type CadernoRun struct {
	ID                   int64      `json:"id"`
	FirmID               int64      `json:"firm_id"`
	Tribunal             string     `json:"tribunal"`
	CadernoDate          date.Date  `json:"caderno_date"`
	CadernoVersion       *int       `json:"caderno_version"`
	Status               string     `json:"status"`
	ItemsScanned         int64      `json:"items_scanned" db:",default"`
	ItemsMatched         int        `json:"items_matched" db:",default"`
	MatchedByCNJ         int        `json:"matched_by_cnj" db:",default"`
	MatchedByOAB         int        `json:"matched_by_oab" db:",default"`
	ItemsAlreadyImported int        `json:"items_already_imported" db:",default"`
	ItemsMissed          int        `json:"items_missed" db:",default"`
	Bytes                int64      `json:"bytes" db:",default"`
	DurationMS           int64      `json:"duration_ms" db:",default"`
	HashOK               *bool      `json:"hash_ok"`
	Error                *string    `json:"error"`
	StartedAt            time.Time  `json:"started_at"`
	FinishedAt           *time.Time `json:"finished_at"`
	CreatedAt            time.Time  `json:"created_at"`
	UpdatedAt            time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (CadernoRun) TableName() string { return "caderno_runs" }
