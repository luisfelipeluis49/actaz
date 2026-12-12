package publications

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	pubs "github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// manageable is the publication of the route, once the member may triage.
func manageable(r *web.Request) (models.Publication, error) {
	row, err := findPublication(r)
	if err != nil {
		return row, err
	}

	return row, auth.Authorize(r, policies.ManagePublications())
}

// refuse is a 422 on one field.
func refuse(field, message string) error {
	var errs validation.Errors
	errs.Add(field, message)

	return &web.InputError{Fields: errs}
}

// record writes one audit entry: ids and enumerated values only.
func record(ctx context.Context, action string, id int64, metadata map[string]any) error {
	firmID, userID := tenancy.FirmID(ctx), models.CurrentUser(ctx).ID
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &userID, Action: action, SubjectType: subjectType, SubjectID: &id, Metadata: metadata,
	})

	return err
}

// Link links the publication to a case by hand.
func Link(r *web.Request) *web.Response {
	row, err := manageable(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[LinkInput]()
	if err == nil {
		err = link(r, &row, *in.LegalCaseID)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(showPath(row.ID)).With("status", "Publicação vinculada ao processo.")
}

func link(r *web.Request, p *models.Publication, caseID int64) error {
	if _, err := legalcase.FindVisible(r, caseID); err != nil {
		return refuse("legal_case_id", "Selecione um processo do escritório.")
	}
	previous := p.LegalCaseID
	if err := relink(r, p, caseID); err != nil {
		return err
	}

	return record(r, "publication.linked", p.ID, map[string]any{"legal_case_id": caseID, "previous_legal_case_id": previous})
}

// relink stores the manual link; a pending unmatched publication becomes matched.
func relink(r *web.Request, p *models.Publication, caseID int64) error {
	status := p.Status
	if status == models.PublicationUnmatched {
		status = models.PublicationMatched
	}
	err := model.Update(r, p, map[string]any{
		"legal_case_id": caseID, "match_reason": models.MatchManual, "matched_by_user_id": models.CurrentUser(r).ID, "status": status,
	})
	if err != nil {
		return err
	}

	// Linking to (or away from) a sealed case encrypts (or decrypts) the publication (#28).
	return pubs.SyncSealing(r, p)
}

// Dismiss dismisses a pending publication with a reason.
func Dismiss(r *web.Request) *web.Response {
	row, err := manageable(r)
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[DismissalInput]()
	if err == nil {
		err = dismiss(r, &row, in.Reason)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(showPath(row.ID)).With("status", "Publicação descartada.")
}

func dismiss(r *web.Request, p *models.Publication, reason string) error {
	if !p.IsPending() {
		return refuse("reason", "Só é possível descartar publicações pendentes de triagem.")
	}
	if err := model.Update(r, p, map[string]any{"status": models.PublicationDismissed, "dismissed_reason": trimmed(reason)}); err != nil {
		return err
	}
	if err := pubs.PurgeIndex(r, p.FirmID, p.ID); err != nil {
		return err
	}

	return record(r, "publication.dismissed", p.ID, map[string]any{"legal_case_id": p.LegalCaseID})
}

// Restore returns a dismissed publication to the inbox.
func Restore(r *web.Request) *web.Response {
	row, err := manageable(r)
	if err == nil && row.Status == models.PublicationDismissed {
		err = restore(r, &row)
	}
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(showPath(row.ID)).With("status", "Publicação devolvida à caixa de entrada.")
}

func restore(r *web.Request, p *models.Publication) error {
	status := models.PublicationUnmatched
	if p.LegalCaseID != nil {
		status = models.PublicationMatched
	}
	if err := model.Update(r, p, map[string]any{"status": status, "dismissed_reason": nil}); err != nil {
		return err
	}

	return record(r, "publication.restored", p.ID, map[string]any{"status": status})
}
