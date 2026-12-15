package models

import (
	"time"

	"go.laravel.com/crypt"
)

// Process monitoring permission, movement statuses, and audit/notification constants (#70, ADR 0073).
const (
	PermissionMonitorManage = "monitoramento.gerir"

	MovementNova   = "nova"
	MovementLida   = "lida"
	MovementTriada = "triada"

	SubjectProcessMonitor   = "ProcessMonitor"
	SubjectProcessMovement  = "ProcessMovement"
	NotificationKindProcess = "processo.andamento"
)

// ProcessMonitor tracks court movements of one judicial case through an external aggregator.
type ProcessMonitor struct {
	ID                  int64                   `json:"id"`
	FirmID              int64                   `json:"firm_id"`
	LegalCaseID         int64                   `json:"legal_case_id"`
	CNJNumberEncrypted  crypt.Encrypted[string] `json:"-" db:"cnj_number_encrypted"`
	Tribunal            string                  `json:"tribunal"`
	Provider            string                  `json:"provider"`
	Active              bool                    `json:"active" db:",default"`
	LastCheckedAt       *time.Time              `json:"last_checked_at"`
	LastError           *string                 `json:"last_error"`
	ConsecutiveFailures int32                   `json:"consecutive_failures" db:",default"`
	CreatedByUserID     *int64                  `json:"created_by_user_id"`
	Revision            int64                   `json:"revision" db:",default"`
	CreatedAt           time.Time               `json:"created_at"`
	UpdatedAt           time.Time               `json:"updated_at"`
}

// TableName is `process_monitors`.
func (ProcessMonitor) TableName() string { return "process_monitors" }

// ProcessMovement is one court movement (andamento) fetched for a ProcessMonitor.
type ProcessMovement struct {
	ID                   int64                   `json:"id"`
	FirmID               int64                   `json:"firm_id"`
	MonitorID            int64                   `json:"monitor_id"`
	Source               string                  `json:"source"`
	SourceMovementID     string                  `json:"source_movement_id"`
	OccurredAt           time.Time               `json:"occurred_at"`
	Code                 *string                 `json:"code"`
	DescriptionEncrypted crypt.Encrypted[string] `json:"-" db:"description_encrypted"`
	RawSHA256            string                  `json:"-" db:"raw_sha256"`
	Status               string                  `json:"status" db:",default"`
	ReadByUserID         *int64                  `json:"read_by_user_id"`
	TriagedByUserID      *int64                  `json:"triaged_by_user_id"`
	HandledAt            *time.Time              `json:"handled_at"`
	Revision             int64                   `json:"revision" db:",default"`
	CreatedAt            time.Time               `json:"created_at"`
}

// TableName is `process_movements`.
func (ProcessMovement) TableName() string { return "process_movements" }
