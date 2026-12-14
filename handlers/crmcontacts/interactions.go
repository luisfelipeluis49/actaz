package crmcontacts

import (
	"context"
	"database/sql"
	"errors"
	"strconv"
	"strings"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmevents"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const saoPauloZone = "America/Sao_Paulo"

// StoreInteractionInput validates a contact timeline entry.
type StoreInteractionInput struct {
	Kind          *string `json:"kind"`
	Direction     *string `json:"direction"`
	OccurredAt    string  `json:"occurred_at"`
	Summary       string  `json:"summary"`
	ForScheduling bool    `json:"for_scheduling"`
	OpportunityID *int64  `json:"opportunity_id"`
}

// Authorize passes authenticated users to the handler's permission check.
func (StoreInteractionInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates the interaction input fields in pt-BR.
func (f *StoreInteractionInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Kind, rule.In(models.InteractionKinds...).Message("Selecione um tipo de interação válido.")),
		rule.Field(&f.Direction, rule.In(models.InteractionDirections...).Message("Selecione uma direção válida.")),
		rule.Field(&f.OccurredAt, rule.Required.Message("Informe a data e a hora da interação.")),
		rule.Field(&f.Summary, rule.Required.Message("Informe o resumo da interação."), rule.Max(2000).Message("Use até :max caracteres.")),
	)
}

type interactionTargets struct {
	CorrectsInteractionID *int64 `json:"corrects_interaction_id"`
	OpportunityID         *int64 `json:"opportunity_id"`
}

type interactionCategory struct {
	ID             int64  `db:"id"`
	Kind           string `db:"kind"`
	Direction      string `db:"direction"`
	Administrative bool   `db:"administrative"`
	OpportunityID  *int64 `db:"opportunity_id"`
}

// StoreInteraction handles POST /erp/crm/contacts/{id}/interactions.
func StoreInteraction(r *web.Request) *web.Response {
	member := tenancy.From(r)
	supervised := member != nil && member.Membership.SupervisionKind != nil
	if err := authorizeInteractionGate(r, supervised); err != nil {
		return web.Fail(err)
	}
	contact, err := findContact(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := runStoreInteraction(r, contact, supervised); err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/contacts/" + strconv.FormatInt(contact.ID, 10))
}

func authorizeInteractionGate(r *web.Request, supervised bool) error {
	if supervised {
		return auth.Authorize(r, policies.ViewContacts())
	}

	return auth.Authorize(r, policies.ManageContacts())
}

func runStoreInteraction(r *web.Request, contact models.Contact, supervised bool) error {
	targets, err := r.Bind[interactionTargets]()
	if err != nil {
		return httperr.NotFound()
	}

	return db.Transaction(r, func(ctx context.Context) error {
		if _, err := db.SelectOne[int64](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ? FOR UPDATE", contact.FirmID, contact.ID); err != nil {
			return httperr.NotFound()
		}
		orig, legalAccess, err := resolveTargets(ctx, r, contact, targets, supervised)
		if err != nil {
			return err
		}

		return validateAndCreateInteraction(ctx, r, contact, targets, orig, legalAccess)
	})
}

func resolveTargets(ctx context.Context, r *web.Request, contact models.Contact, targets interactionTargets, supervised bool) (*interactionCategory, bool, error) {
	if err := checkTargetOpportunity(ctx, contact.FirmID, contact.ID, targets.OpportunityID); err != nil {
		return nil, false, err
	}
	legalAccess := policies.CanPerformLegalTriage(r)
	orig, err := findOriginalInteraction(ctx, contact.FirmID, contact.ID, targets.CorrectsInteractionID, legalAccess || supervised)
	if err != nil {
		return nil, false, err
	}
	if supervised {
		if err := authorizeSupervisedTarget(ctx, r, contact.FirmID, orig, targets.OpportunityID); err != nil {
			return nil, false, err
		}
		legalAccess = true
	}

	return orig, legalAccess, nil
}

func checkTargetOpportunity(ctx context.Context, firmID, contactID int64, oppID *int64) error {
	if oppID == nil {
		return nil
	}
	_, err := model.Query[models.Opportunity]().WhereEq("firm_id", firmID).WhereEq("contact_id", contactID).
		WhereEq("id", *oppID).First(ctx)
	if err != nil {
		return httperr.NotFound()
	}

	return nil
}

func findOriginalInteraction(ctx context.Context, firmID, contactID int64, correctsID *int64, includeLegal bool) (*interactionCategory, error) {
	if correctsID == nil {
		return nil, nil
	}
	q := db.Table("contact_interactions").Select("id", "kind", "direction", "administrative", "opportunity_id").
		WhereEq("firm_id", firmID).WhereEq("contact_id", contactID).WhereEq("id", *correctsID)
	if !includeLegal {
		q = q.WhereEq("administrative", true)
	}
	row, err := q.First[interactionCategory](ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, httperr.NotFound()
	}

	return &row, err
}

func authorizeSupervisedTarget(ctx context.Context, r *web.Request, firmID int64, orig *interactionCategory, oppID *int64) error {
	targetID := oppID
	if orig != nil {
		targetID = orig.OpportunityID
	}
	if targetID == nil {
		return httperr.Field("opportunity_id", "Vincule a interação a uma oportunidade em que você atua como assistente.")
	}
	opp, err := crmfunnel.LockOpportunity(ctx, firmID, *targetID)
	if err != nil {
		return err
	}

	return auth.Authorize(r, policies.AssistOpportunity(&opp))
}

func validateAndCreateInteraction(ctx context.Context, r *web.Request, contact models.Contact, targets interactionTargets, orig *interactionCategory, legalAccess bool) error {
	input, err := r.Validate[StoreInteractionInput]()
	if err != nil {
		return err
	}
	occurredAt, err := parseSaoPauloLocal(input.OccurredAt)
	if err != nil {
		return err
	}
	summary := strings.TrimSpace(input.Summary)
	if summary == "" {
		return httperr.Field("summary", "Informe o resumo da interação.")
	}

	return persistInteraction(ctx, contact, models.CurrentUser(r).ID, input, targets, orig, legalAccess, occurredAt, summary)
}

func persistInteraction(ctx context.Context, contact models.Contact, actorID int64, input StoreInteractionInput, targets interactionTargets, orig *interactionCategory, legalAccess bool, occurredAt time.Time, summary string) error {
	kind, dir, admin, oppID, err := resolveCategory(ctx, contact, input, orig, targets.OpportunityID, legalAccess)
	if err != nil {
		return err
	}
	sealedSummary := crypt.NewEncrypted(summary)
	entry := models.ContactInteraction{
		FirmID: contact.FirmID, ContactID: contact.ID, AuthorUserID: &actorID,
		Kind: kind, Direction: dir, OccurredAt: occurredAt, Administrative: admin,
		Summary: &sealedSummary, CorrectsID: targets.CorrectsInteractionID, OpportunityID: oppID,
	}
	if err := model.Create(ctx, &entry); err != nil {
		return err
	}

	return crmevents.InteractionLogged(ctx, crmevents.Interaction{
		FirmID: contact.FirmID, Actor: &actorID, ContactID: contact.ID,
		ID: entry.ID, Direction: entry.Direction, CorrectsID: entry.CorrectsID,
	})
}

func resolveCategory(ctx context.Context, contact models.Contact, input StoreInteractionInput, orig *interactionCategory, linkedOpp *int64, legalAccess bool) (string, string, bool, *int64, error) {
	if orig != nil {
		exists, err := model.Query[models.ContactInteraction]().WhereEq("firm_id", contact.FirmID).
			WhereEq("contact_id", contact.ID).WhereEq("corrects_interaction_id", orig.ID).Exists(ctx)
		if err != nil {
			return "", "", false, nil, err
		}
		if exists {
			return "", "", false, nil, httperr.Field("corrects_interaction_id", "Este registro já foi corrigido.")
		}

		return orig.Kind, orig.Direction, orig.Administrative, orig.OpportunityID, nil
	}

	return newInteractionCategory(input, linkedOpp, legalAccess)
}

func newInteractionCategory(input StoreInteractionInput, linkedOpp *int64, legalAccess bool) (string, string, bool, *int64, error) {
	if input.Kind == nil {
		return "", "", false, nil, httperr.Field("kind", "Selecione o tipo de interação.")
	}
	if input.Direction == nil {
		return "", "", false, nil, httperr.Field("direction", "Selecione a direção.")
	}
	kind, dir := *input.Kind, *input.Direction
	admin := kind == "agendamento" || kind == "documentos" || ((kind == "ligacao" || kind == "email") && dir == "saida" && input.ForScheduling)
	if !legalAccess && !admin {
		return "", "", false, nil, httperr.Field("kind", "Registre apenas interações administrativas.")
	}

	return kind, dir, admin, linkedOpp, nil
}

func parseSaoPauloLocal(raw string) (time.Time, error) {
	loc, err := time.LoadLocation(saoPauloZone)
	if err != nil {
		return time.Time{}, err
	}
	parsed, err := time.ParseInLocation("2006-01-02T15:04", raw, loc)
	if err != nil {
		return time.Time{}, httperr.Field("occurred_at", "Informe data e hora válidas.")
	}
	if !isUniqueLocalTime(parsed, raw, loc) {
		return time.Time{}, httperr.Field("occurred_at", "Escolha um horário que exista e não se repita no fuso de São Paulo.")
	}

	return parsed.UTC(), nil
}

func isUniqueLocalTime(t time.Time, raw string, loc *time.Location) bool {
	if t.In(loc).Format("2006-01-02T15:04") != raw {
		return false
	}
	prev := t.Add(-time.Hour).In(loc).Format("2006-01-02T15:04")
	next := t.Add(time.Hour).In(loc).Format("2006-01-02T15:04")

	return prev != raw && next != raw
}
