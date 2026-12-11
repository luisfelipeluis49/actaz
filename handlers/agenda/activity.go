package agenda

import (
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// record appends an audit entry for the acting member. Metadata holds IDs and
// enumerated values only, never free text of a sealed case (AGENTS.md rule 3).
func record(r *web.Request, action, subject string, id int64, metadata map[string]any) error {
	firmID, userID := tenancy.FirmID(r), models.CurrentUser(r).ID
	_, err := models.RecordActivity(r, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: action, SubjectType: subject, SubjectID: &id, Metadata: metadata,
	})

	return err
}
