package courtevents

import (
	"context"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// DossierSection is the "Audiências" and "Perícias" part of a case dossier; the
// caller has already authorised the case view.
func DossierSection(ctx context.Context, c *models.LegalCase) (pages.CourtEventsSection, error) {
	title, err := caseLabel(ctx, c)
	if err != nil {
		return pages.CourtEventsSection{}, err
	}
	l, err := labelsFor(ctx, c.FirmID, []legalcase.CaseOption{title})
	if err != nil {
		return pages.CourtEventsSection{}, err
	}
	hearings, examinations, err := recordsOf(ctx, c)
	if err != nil {
		return pages.CourtEventsSection{}, err
	}

	return sectionOf(ctx, hearings, examinations, l), nil
}

// recordsOf are the hearings, latest first, and the examinations of the case.
func recordsOf(ctx context.Context, c *models.LegalCase) ([]models.Hearing, []models.ExpertExamination, error) {
	hearings, err := model.Query[models.Hearing]().WhereEq("firm_id", c.FirmID).WhereEq("legal_case_id", c.ID).
		OrderByDesc("starts_at").OrderByDesc("id").Get(ctx)
	if err != nil {
		return nil, nil, err
	}
	examinations, err := model.Query[models.ExpertExamination]().WhereEq("firm_id", c.FirmID).WhereEq("legal_case_id", c.ID).
		OrderByDesc("id").Get(ctx)

	return hearings, examinations, err
}

func sectionOf(ctx context.Context, h []models.Hearing, e []models.ExpertExamination, l labels) pages.CourtEventsSection {
	manage := tenancy.Can(ctx, policies.PermissionCasesManage)

	return pages.CourtEventsSection{
		Hearings: hearingViews(h, l), Examinations: examinationViews(e, l), Members: l.members,
		DerivedRules: models.ExaminationRules, HearingRules: models.HearingRules, CanManage: manage, CanCreateDeadlines: manage,
	}
}

// caseLabel is the case as the labels need it: its text is read through the
// case text so a sealed case shows its decrypted title.
func caseLabel(ctx context.Context, c *models.LegalCase) (legalcase.CaseOption, error) {
	text := legalcase.TextOf(c)

	return legalcase.CaseOption{ID: c.ID, Title: text.Title, CaseNumber: text.CaseNumber, Status: c.Status}, nil
}
