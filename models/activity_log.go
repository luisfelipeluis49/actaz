package models

import (
	"bytes"
	"context"
	"encoding/json"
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

// Activity describes an entry. Metadata is a typed struct per action (or a map), holding identifiers and enumerated
// values only; RecordActivity converts it to JSON once.
type Activity struct {
	FirmID      *int64
	UserID      *int64
	Action      string
	SubjectType string
	SubjectID   *int64
	Metadata    any
}

// ErrSensitiveMetadata is returned when metadata has a key that names sealed or secret data. The message never carries
// the key or the value.
var ErrSensitiveMetadata = errors.New("activity log: metadata must not carry sealed or secret data")

// sensitiveKeys are exact metadata key names that must never reach the log (AGENTS.md rule 3): a key like these means a
// caller is about to log a secret or sealed content. Names are matched exactly, because the Rust app logs keys such as
// `vault_document_id`, `document_kind`, `credentials_deleted` and `monthly_token_budget`, which hold ids and counts.
var sensitiveKeys = map[string]bool{
	"password": true, "new_password": true, "secret": true, "token": true, "access_token": true, "refresh_token": true,
	"api_key": true, "sealed_text": true, "sealed_content": true, "sealed_payload": true, "cpf": true, "cnpj": true,
	"case_number": true, "content": true, "plaintext": true,
}

// checkMetadata walks the whole document, so a sensitive key nested in an object or in an array is refused too.
func checkMetadata(value any) error {
	switch v := value.(type) {
	case map[string]any:
		for key, inner := range v {
			if sensitiveKeys[strings.ToLower(key)] || checkMetadata(inner) != nil {
				return ErrSensitiveMetadata
			}
		}
	case []any:
		for _, inner := range v {
			if checkMetadata(inner) != nil {
				return ErrSensitiveMetadata
			}
		}
	}

	return nil
}

// metadataDocument converts the typed metadata to the JSON object stored in the row. Numbers stay exact (json.Number).
func metadataDocument(metadata any) (map[string]any, error) {
	if metadata == nil {
		return map[string]any{}, nil
	}
	raw, err := json.Marshal(metadata)
	if err != nil {
		return nil, err
	}
	doc := map[string]any{}
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.UseNumber()
	if err := decoder.Decode(&doc); err != nil {
		return nil, err
	}

	return doc, nil
}

// RecordActivity appends an entry. created_at is written in UTC, as `timestamp without time zone` expects.
func RecordActivity(ctx context.Context, a Activity) (ActivityLog, error) {
	doc, err := metadataDocument(a.Metadata)
	if err != nil {
		return ActivityLog{}, err
	}
	if err := checkMetadata(doc); err != nil {
		return ActivityLog{}, err
	}
	entry := ActivityLog{
		FirmID: a.FirmID, UserID: a.UserID, Action: a.Action, SubjectID: a.SubjectID,
		Metadata: db.JSON[map[string]any]{V: doc}, CreatedAt: date.Now(ctx).UTC(),
	}
	if a.SubjectType != "" {
		entry.SubjectType = &a.SubjectType
	}

	err = model.Create(ctx, &entry)

	return entry, err
}

// ActivityForFirm returns a firm's entries, newest first. Every read of the log is scoped by firm (AGENTS.md rule 1).
func ActivityForFirm(ctx context.Context, firmID int64, limit int) ([]ActivityLog, error) {
	return model.Query[ActivityLog]().WhereEq("firm_id", firmID).OrderByDesc("id").Limit(limit).Get(ctx)
}
