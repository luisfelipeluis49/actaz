package crmchecklists

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"strconv"
	"strings"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// Apply handles POST /erp/crm/opportunities/{opportunity_id}/checklists/{template_id}.
func Apply(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageChecklists()); err != nil {
		return web.Fail(err)
	}
	opp, tmpl, err := resolveApplyTargets(r)
	if err != nil {
		return web.Fail(err)
	}
	if err := applyChecklist(r, opp, tmpl); err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/contacts/" + strconv.FormatInt(opp.ContactID, 10))
}

func resolveApplyTargets(r *web.Request) (models.Opportunity, models.IntakeChecklistTemplate, error) {
	oppID, err := r.PathInt("opportunity_id")
	if err != nil {
		return models.Opportunity{}, models.IntakeChecklistTemplate{}, httperr.NotFound()
	}
	opp, err := crmfunnel.FindOpportunity(r, tenancy.FirmID(r), oppID)
	if err != nil {
		return models.Opportunity{}, models.IntakeChecklistTemplate{}, err
	}
	tmpl, err := findTemplateFromRoute(r, "template_id")

	return opp, tmpl, err
}

func applyChecklist(r *web.Request, opp models.Opportunity, tmpl models.IntakeChecklistTemplate) error {
	member := tenancy.From(r)
	actorID, memberID := member.Membership.UserID, member.Membership.ID
	itemsRaw, _ := json.Marshal(tmpl.Items.V)

	return db.Transaction(r, func(ctx context.Context) error {
		return insertAppliedChecklist(ctx, opp, tmpl, memberID, actorID, string(itemsRaw))
	})
}

func insertAppliedChecklist(ctx context.Context, opp models.Opportunity, tmpl models.IntakeChecklistTemplate, memberID, actorID int64, itemsJSON string) error {
	checklistID, err := db.SelectOne[int64](ctx, `INSERT INTO intake_checklists (firm_id, contact_id, opportunity_id, template_id, name)
		VALUES (?, ?, ?, ?, ?) RETURNING id`, opp.FirmID, opp.ContactID, opp.ID, tmpl.ID, tmpl.Name)
	if err != nil {
		return err
	}
	if _, err := db.Exec(ctx, `INSERT INTO intake_checklist_items (firm_id, checklist_id, position, label, required, kind, status_member_id)
		SELECT ?, ?, position::int, item->>'label', (item->>'required')::boolean, item->>'kind', ?
		FROM jsonb_array_elements(?::jsonb) WITH ORDINALITY AS entry(item, position)`,
		opp.FirmID, checklistID, memberID, itemsJSON); err != nil {
		return err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &opp.FirmID, UserID: &actorID, Action: "intake_checklist.applied",
		SubjectType: "IntakeChecklist", SubjectID: &checklistID,
		Metadata: map[string]any{"opportunity_id": opp.ID, "template_id": tmpl.ID},
	})

	return err
}

// StatusInput validates updating one intake checklist item's status.
type StatusInput struct {
	Status       string  `json:"status"`
	WaiverReason *string `json:"waiver_reason"`
}

// Authorize passes authenticated requests to the handler's permission check.
func (StatusInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules validates item status and waiver reason length in pt-BR.
func (f *StatusInput) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Status, rule.Required.Message("Selecione um status válido."), rule.In(models.ChecklistItemStatuses...).Message("Selecione um status válido.")),
		rule.Field(&f.WaiverReason, rule.Max(160).Message("Use até :max caracteres.")),
	)
}

type itemState struct {
	ChecklistID  int64   `db:"checklist_id"`
	ContactID    int64   `db:"contact_id"`
	Status       string  `db:"status"`
	WaiverReason *string `db:"waiver_reason"`
}

// UpdateItem handles PATCH /erp/crm/checklist-items/{id}.
func UpdateItem(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ManageChecklists()); err != nil {
		return web.Fail(err)
	}
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}
	contactID, err := updateChecklistItem(r, id)
	if err != nil {
		return web.Fail(err)
	}

	return web.Redirect("/erp/crm/contacts/" + strconv.FormatInt(contactID, 10))
}

func updateChecklistItem(r *web.Request, id int64) (int64, error) {
	member := tenancy.From(r)
	firmID, memberID, actorID := member.Firm.ID, member.Membership.ID, member.Membership.UserID
	var contactID int64
	err := db.Transaction(r, func(ctx context.Context) error {
		item, err := lockChecklistItem(ctx, firmID, id)
		if err != nil {
			return err
		}
		contactID = item.ContactID
		input, err := r.Validate[StatusInput]()
		if err != nil {
			return err
		}

		return applyItemStatus(ctx, firmID, id, memberID, actorID, item, input)
	})

	return contactID, err
}

func lockChecklistItem(ctx context.Context, firmID, id int64) (itemState, error) {
	row, err := db.SelectOne[itemState](ctx, `SELECT item.checklist_id, checklist.contact_id, item.status, item.waiver_reason
		FROM intake_checklist_items AS item
		JOIN intake_checklists AS checklist ON checklist.firm_id = item.firm_id AND checklist.id = item.checklist_id
		WHERE item.firm_id = ? AND item.id = ? FOR UPDATE OF item`, firmID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return itemState{}, httperr.NotFound()
	}

	return row, err
}

func applyItemStatus(ctx context.Context, firmID, id, memberID, actorID int64, item itemState, input StatusInput) error {
	reason, err := validateWaiverReason(input.Status, input.WaiverReason)
	if err != nil || (item.Status == input.Status && equalStringPtr(item.WaiverReason, reason)) {
		return err
	}
	if _, err := db.Exec(ctx, `UPDATE intake_checklist_items
		SET status = ?, waiver_reason = ?, status_member_id = ?, status_at = now()
		WHERE firm_id = ? AND id = ?`, input.Status, reason, memberID, firmID, id); err != nil {
		return err
	}
	_, err = models.RecordActivity(ctx, models.Activity{
		FirmID: &firmID, UserID: &actorID, Action: "intake_checklist_item.status_changed",
		SubjectType: "IntakeChecklistItem", SubjectID: &id,
		Metadata: map[string]any{"checklist_id": item.ChecklistID, "from_status": item.Status, "to_status": input.Status},
	})

	return err
}

func validateWaiverReason(status string, raw *string) (*string, error) {
	var reason *string
	if raw != nil && strings.TrimSpace(*raw) != "" {
		v := strings.TrimSpace(*raw)
		reason = &v
	}
	if status == "dispensado" && reason == nil {
		return nil, httperr.Field("waiver_reason", "Informe um motivo para dispensar o item.")
	}
	if status != "dispensado" && reason != nil {
		return nil, httperr.Field("waiver_reason", "Informe um motivo apenas ao dispensar o item.")
	}

	return reason, nil
}

func equalStringPtr(a, b *string) bool {
	if a == nil || b == nil {
		return a == b
	}

	return *a == *b
}
