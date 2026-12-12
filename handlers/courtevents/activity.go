package courtevents

import (
	"time"

	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// The audited record kinds (activity_log.subject_type), as Rust wrote them.
const (
	subjectHearing     = "Hearing"
	subjectExamination = "ExpertExamination"
)

// record writes one audit entry. Metadata holds ids, enumerated values and
// field names only, never free text of a sealed case (AGENTS.md rule 3).
func record(r *web.Request, action, subject string, id int64, metadata map[string]any) error {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: action, SubjectType: subject, SubjectID: &id, Metadata: metadata,
	})

	return err
}

// change is one field of a record and whether an edit moved it.
type change struct {
	name    string
	differs bool
}

// changedNames lists, in order, the fields an edit changed.
func changedNames(fields ...change) []string {
	names := []string{}
	for _, f := range fields {
		if f.differs {
			names = append(names, f.name)
		}
	}

	return names
}

// logEdit logs `<prefix>.updated` with the changed field names and, apart,
// `<prefix>.status_changed`.
func logEdit(r *web.Request, prefix, subject string, id, caseID int64, fields []string, from, to string) error {
	if len(fields) > 0 {
		meta := map[string]any{"legal_case_id": caseID, "fields": fields}
		if err := record(r, prefix+".updated", subject, id, meta); err != nil {
			return err
		}
	}
	if from == to {
		return nil
	}

	return record(r, prefix+".status_changed", subject, id, map[string]any{"legal_case_id": caseID, "from": from, "to": to})
}

func differs[T comparable](a, b *T) bool {
	if a == nil || b == nil {
		return a != b
	}

	return *a != *b
}

func timeDiffers(a, b *time.Time) bool {
	if a == nil || b == nil {
		return a != b
	}

	return !a.Equal(*b)
}
