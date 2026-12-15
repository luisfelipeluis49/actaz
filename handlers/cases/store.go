package cases

import (
	"context"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const subjectCase = "LegalCase"

// CreatedMeta is what the creation log keeps.
type CreatedMeta struct {
	CaseType string `json:"case_type"`
	Status   string `json:"status"`
}

// Store registers a case. Only a member who may manage sealed cases can seal one
// at creation; the others get the level they chose, or the firm's default.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.CreateCase()); err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[CaseInput]()
	if err != nil {
		return web.Fail(err)
	}
	attrs, refusal := resolve(r, in, nil)
	if refusal != nil {
		return refusal
	}
	created, err := create(r, in, attrs)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect(showPath(created.ID)).With("status", "Caso cadastrado com sucesso.")
}

// levelFor is the sealed flag and the level of a new case.
func levelFor(r *web.Request, in CaseInput) (bool, string, error) {
	requested := ""
	if in.ConfidentialityLevel != nil {
		requested = *in.ConfidentialityLevel
	}
	sealed := tenancy.Can(r, policies.PermissionSealedManage) && (in.IsSealed || requested == models.LevelSealed)
	switch {
	case sealed:
		return true, models.LevelSealed, nil
	case requested == models.LevelNormal || requested == models.LevelConfidential:
		return false, requested, nil
	default:
		level, err := legalcase.DefaultLevel(r, tenancy.FirmID(r))

		return false, level, err
	}
}

func create(r *web.Request, in CaseInput, attrs attributes) (models.LegalCase, error) {
	sealed, level, err := levelFor(r, in)
	if err != nil {
		return models.LegalCase{}, err
	}
	stored, err := legalcase.StoredText(r, tenancy.FirmID(r), attrs.Text, sealed)
	if err != nil {
		return models.LegalCase{}, err
	}
	row := newCase(tenancy.FirmID(r), sealed, level, attrs, stored)
	err = db.Transaction(r, func(ctx context.Context) error { return persist(ctx, r, &row, sealed) })

	return row, err
}

func persist(ctx context.Context, r *web.Request, row *models.LegalCase, sealed bool) error {
	if err := model.Create(ctx, row); err != nil {
		return err
	}
	actor := models.CurrentUser(r).ID
	if err := addInitialMembersIfRestricted(ctx, row, sealed, actor); err != nil {
		return err
	}
	if err := record(ctx, row, actor, "legal_case.created", CreatedMeta{CaseType: row.CaseType, Status: row.Status}); err != nil {
		return err
	}
	if err := cancelLinkedFollowUps(ctx, row.FirmID, row.ContactID); err != nil {
		return err
	}
	if !sealed {
		return nil
	}
	return record(ctx, row, actor, "legal_case.sealed", struct{}{})
}

func addInitialMembersIfRestricted(ctx context.Context, row *models.LegalCase, sealed bool, actor int64) error {
	if !sealed && row.ConfidentialityLevel != models.LevelConfidential {
		return nil
	}
	return legalcase.AddInitialMembers(ctx, row, actor)
}

func cancelLinkedFollowUps(ctx context.Context, firmID int64, contactID *int64) error {
	if contactID == nil {
		return nil
	}
	_, err := crmfollowups.CancelOpen(ctx, firmID, crmfollowups.Scope{ContactID: *contactID}, crmfollowups.CancelCaseOpened, nil)

	return err
}

func newCase(firmID int64, sealed bool, level string, a attributes, s legalcase.Stored) models.LegalCase {
	row := models.LegalCase{
		FirmID: firmID, IsSealed: sealed, ConfidentialityLevel: level, Title: s.Title, CaseNumber: s.CaseNumber,
		Subject: s.Subject, OpposingParty: s.OpposingParty, Description: s.Description, CaseNumberIndex: s.CaseNumberIndex,
		CaseType: a.CaseType, Status: a.Status, Court: a.Court, CourtUnit: a.CourtUnit, District: a.District, State: a.State,
		Instance: a.Instance, Phase: a.Phase, PracticeArea: a.PracticeArea, CauseValueCents: a.CauseValueCents,
		OpenedOn: a.OpenedOn, ClosedOn: a.ClosedOn, ContactID: a.ContactID, ResponsibleUserID: a.ResponsibleUserID,
		Currency: "BRL",
	}
	if s.SealedText != nil {
		row.SealedText = &crypt.Encrypted[models.CaseText]{Value: *s.SealedText}
	}

	return row
}

// record appends an activity entry of the case: names and ids, never text.
func record(ctx context.Context, c *models.LegalCase, actor int64, action string, metadata any) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &c.FirmID, UserID: &actor, Action: action, SubjectType: subjectCase, SubjectID: &c.ID, Metadata: metadata,
	})

	return err
}
