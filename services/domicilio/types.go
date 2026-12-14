// Package domicilio implements Domicílio Judicial Eletrônico business logic,
// evaluation, sync, opening, key rotation, and retention (#82, ADR 0020).
package domicilio

import (
	"context"
	"database/sql"
	"errors"

	"go.laravel.com/auth"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/domicilioapi"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/team"
)

// AdminPrefix prefixes all administrative activity_log actions on Domicílio.
const AdminPrefix = "domicilio.admin."

// Type aliases for convenience across callers and tests.
type (
	API                 = domicilioapi.API
	APIAuth             = domicilioapi.APIAuth
	APIError            = domicilioapi.APIError
	ListQuery           = domicilioapi.ListQuery
	ListedCommunication = domicilioapi.ListedCommunication
	OpenResult          = domicilioapi.OpenResult
)

// FindVisibleCommunication returns the firm communication if visible to userID, else 404.
func FindVisibleCommunication(ctx context.Context, userID, firmID, id int64) (*models.DomicilioCommunication, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return nil, auth.DenyAsNotFound()
	}
	sqlIDs, args := viewer.VisibleCaseIDs(ctx)
	allArgs := append([]any{}, args...)
	found, err := model.Query[models.DomicilioCommunication]().WhereEq("id", id).WhereEq("firm_id", firmID).
		WhereRaw("(legal_case_id IS NULL OR legal_case_id IN ("+sqlIDs+"))", allArgs...).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, auth.DenyAsNotFound()
	}

	return &found, err
}

// VisibleCommunications lists a firm's communications visible to userID, newest first.
func VisibleCommunications(ctx context.Context, userID, firmID int64, clientID *int64) ([]models.DomicilioCommunication, error) {
	viewer, err := legalcase.ViewerFor(ctx, userID, firmID)
	if err != nil || viewer.FirmID == 0 {
		return []models.DomicilioCommunication{}, err
	}
	sqlIDs, args := viewer.VisibleCaseIDs(ctx)
	q := model.Query[models.DomicilioCommunication]().WhereEq("firm_id", firmID).
		WhereRaw("(legal_case_id IS NULL OR legal_case_id IN ("+sqlIDs+"))", args...)
	if clientID != nil {
		q = q.WhereEq("domicilio_client_id", *clientID)
	}

	return q.OrderByDesc("sent_on").OrderByDesc("id").Limit(300).Get(ctx)
}

// RepresentativeForListing returns the oldest registered representative who is still active.
func RepresentativeForListing(ctx context.Context, c *models.DomicilioClient) (*models.DomicilioRepresentative, error) {
	reps, err := model.Query[models.DomicilioRepresentative]().WhereEq("firm_id", c.FirmID).
		WhereEq("domicilio_client_id", c.ID).OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	for i := range reps {
		active, err := team.IsActiveMember(ctx, c.FirmID, reps[i].UserID)
		if err != nil {
			return nil, err
		}
		if active {
			return &reps[i], nil
		}
	}

	return nil, nil
}
