package crmfunnel

import (
	"context"
	"database/sql"
	"errors"
	"slices"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// OpportunityInput validates creating or updating an opportunity card.
type OpportunityInput struct {
	Title               string `json:"title"`
	PracticeArea        string `json:"practice_area"`
	ResponsibleMemberID *int64 `json:"responsible_member_id"`
}

// Authorize checks authenticated access before field validation.
func (OpportunityInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates the opportunity title in pt-BR.
func (f *OpportunityInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Title, rule.Required.Message("Informe um título curto."), rule.Max(80).Message("Use até :max caracteres.")),
	)
}

// Store handles POST /erp/crm/contacts/{id}/opportunities.
func Store(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageLegalFunnel()); err != nil {
		return web.Fail(err)
	}
	contact, err := contactFromRoute(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[OpportunityInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := createOpportunity(r, contact, input); err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/contacts/" + strconv.FormatInt(contact.ID, 10))
}

func contactFromRoute(r *web.Request) (models.Contact, error) {
	contact, err := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r)).FromRoute(r, "id")
	if errors.Is(err, sql.ErrNoRows) {
		return models.Contact{}, httperr.NotFound()
	}

	return contact, err
}

func createOpportunity(r *web.Request, contact models.Contact, input OpportunityInput) error {
	actorID := models.CurrentUser(r).ID

	return db.Transaction(r, func(ctx context.Context) error {
		return insertOpportunityInTx(ctx, contact, actorID, input)
	})
}

func insertOpportunityInTx(ctx context.Context, contact models.Contact, actorID int64, input OpportunityInput) error {
	if err := crmfunnel.LockFunnel(ctx, contact.FirmID); err != nil {
		return err
	}
	if err := validateOpportunityFields(ctx, contact.FirmID, input); err != nil {
		return err
	}
	stage, err := crmfunnel.FirstOpenStage(ctx, contact.FirmID)
	if err != nil {
		return err
	}
	card := models.Opportunity{
		FirmID: contact.FirmID, ContactID: contact.ID, StageID: stage.ID, Title: strings.TrimSpace(input.Title),
		PracticeArea: models.PracticeArea(input.PracticeArea), ResponsibleMemberID: input.ResponsibleMemberID,
	}
	if err := model.Create(ctx, &card); err != nil {
		return err
	}
	return crmfunnel.LogCreated(ctx, &card, &actorID)
}

// Update handles PATCH /erp/crm/funil/oportunidades/{id}.
func Update(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageLegalFunnel()); err != nil {
		return web.Fail(err)
	}
	opp, err := findOpportunityFromRoute(r)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[OpportunityInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := updateOpportunity(r, opp, input); err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/contacts/" + strconv.FormatInt(opp.ContactID, 10))
}

func updateOpportunity(r *web.Request, opp models.Opportunity, input OpportunityInput) error {
	actorID := models.CurrentUser(r).ID

	return db.Transaction(r, func(ctx context.Context) error {
		return updateOpportunityInTx(ctx, opp, actorID, input)
	})
}

func updateOpportunityInTx(ctx context.Context, opp models.Opportunity, actorID int64, input OpportunityInput) error {
	if err := crmfunnel.LockFunnel(ctx, opp.FirmID); err != nil {
		return err
	}
	if err := validateOpportunityFields(ctx, opp.FirmID, input); err != nil {
		return err
	}
	locked, err := crmfunnel.LockOpportunity(ctx, opp.FirmID, opp.ID)
	if err != nil {
		return err
	}
	if _, err := db.Exec(ctx, `UPDATE opportunities SET title = ?, practice_area = ?,
		responsible_member_id = ?, updated_at = now() WHERE firm_id = ? AND id = ?`,
		strings.TrimSpace(input.Title), input.PracticeArea, input.ResponsibleMemberID, opp.FirmID, opp.ID); err != nil {
		return err
	}

	return logOpportunityUpdate(ctx, locked, actorID, input.ResponsibleMemberID)
}

func validateOpportunityFields(ctx context.Context, firmID int64, input OpportunityInput) error {
	if !slices.Contains(models.PracticeAreas, input.PracticeArea) {
		return httperr.Field("practice_area", "Selecione uma área de atuação válida.")
	}
	if input.ResponsibleMemberID == nil {
		return nil
	}
	profile, err := db.SelectOne[string](ctx, `SELECT profiles.name FROM firm_user AS member
		JOIN profiles ON profiles.id = member.profile_id
		WHERE member.firm_id = ? AND member.id = ? AND member.active FOR SHARE OF member`,
		firmID, *input.ResponsibleMemberID)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	if err != nil || (profile != models.ProfileAdministrator && profile != models.ProfileAutonomousLawyer) {
		return httperr.Field("responsible_member_id", "Selecione um advogado ativo do escritório.")
	}

	return nil
}

func logOpportunityUpdate(ctx context.Context, opp models.Opportunity, actorID int64, nextMember *int64) error {
	_, err := models.RecordActivity(ctx, models.Activity{
		FirmID: &opp.FirmID, UserID: &actorID, Action: "opportunity.updated",
		SubjectType: "Opportunity", SubjectID: &opp.ID,
		Metadata: map[string]any{
			"contact_id": opp.ContactID, "from_responsible_member_id": opp.ResponsibleMemberID, "to_responsible_member_id": nextMember,
		},
	})
	if err != nil || equalInt64Ptr(opp.ResponsibleMemberID, nextMember) {
		return err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &opp.FirmID, UserID: &actorID, Action: "opportunity.reassigned",
		SubjectType: "Opportunity", SubjectID: &opp.ID,
		Metadata: map[string]any{"from_responsible_member_id": opp.ResponsibleMemberID, "to_responsible_member_id": nextMember},
	})

	return err
}

func equalInt64Ptr(a, b *int64) bool {
	if a == nil || b == nil {
		return a == b
	}

	return *a == *b
}
