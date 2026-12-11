package models

import (
	"context"
	"errors"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"
)

// ActivityLog is one row of the append-only audit trail (`activity_log`), the same shape as the Rust app's. Rows belong
// to a firm (FirmID is NULL only for events outside any firm, such as a failed sign-in). The package offers Record and
// reads, and no update or delete: a row, once written, stays (AGENTS.md section 1, "Auditability").
type ActivityLog struct {
	ID          int64                   `json:"id"`
	FirmID      *int64                  `json:"firm_id"`
	UserID      *int64                  `json:"user_id"`
	Action      string                  `json:"action"`
	SubjectType *string                 `json:"subject_type"`
	SubjectID   *int64                  `json:"subject_id"`
	SubjectKey  *string                 `json:"subject_key" db:",default"`
	Metadata    db.JSON[map[string]any] `json:"metadata" db:",default"`
	CreatedAt   time.Time               `json:"created_at"`
}

// TableName is `activity_log`, singular, as in the Rust schema.
func (ActivityLog) TableName() string { return "activity_log" }

// Activity describes an entry. Metadata holds identifiers and enumerated values only.
type Activity struct {
	FirmID      *int64
	UserID      *int64
	Action      string
	SubjectType string
	SubjectID   *int64
	Metadata    map[string]any
}

// ErrSensitiveMetadata is returned when metadata has a key that names sealed or secret data. The message never carries
// the key or the value.
var ErrSensitiveMetadata = errors.New("activity log: metadata must not carry sealed or secret data")

// sensitiveKeys are fragments of metadata key names that must never reach the log (AGENTS.md rule 3). Metadata holds
// ids and enumerated values; a key like these means a caller is about to log content.
var sensitiveKeys = []string{"password", "secret", "token", "credential", "sealed", "cpf", "cnpj", "case_number", "document", "content", "plaintext"}

func checkMetadata(metadata map[string]any) error {
	for key := range metadata {
		lower := strings.ToLower(key)
		for _, fragment := range sensitiveKeys {
			if strings.Contains(lower, fragment) {
				return ErrSensitiveMetadata
			}
		}
	}

	return nil
}

// RecordActivity appends an entry. created_at is written in UTC, as `timestamp without time zone` expects.
func RecordActivity(ctx context.Context, a Activity) (ActivityLog, error) {
	if err := checkMetadata(a.Metadata); err != nil {
		return ActivityLog{}, err
	}
	if a.Metadata == nil {
		a.Metadata = map[string]any{}
	}
	entry := ActivityLog{
		FirmID: a.FirmID, UserID: a.UserID, Action: a.Action, SubjectID: a.SubjectID,
		Metadata: db.JSON[map[string]any]{V: a.Metadata}, CreatedAt: date.Now(ctx).UTC(),
	}
	if a.SubjectType != "" {
		entry.SubjectType = &a.SubjectType
	}

	err := model.Create(ctx, &entry)

	return entry, err
}

// ActivityForFirm returns a firm's entries, newest first. Every read of the log is scoped by firm (AGENTS.md rule 1).
func ActivityForFirm(ctx context.Context, firmID int64, limit int) ([]ActivityLog, error) {
	return model.Query[ActivityLog]().WhereEq("firm_id", firmID).OrderByDesc("id").Limit(limit).Get(ctx)
}
