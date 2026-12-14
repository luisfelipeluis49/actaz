package crmcontacts

import (
	"database/sql"
	"errors"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/pagination"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmcapture"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const timelinePerPage = 20

// Show renders Erp/Crm/ContactDetail with encrypted history and no-store cache.
func Show(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}
	contact, err := findContact(r)
	if err == nil {
		err = auth.Authorize(r, policies.ViewContact(&contact))
	}
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildDetailPage(r, contact)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func findContact(r *web.Request) (models.Contact, error) {
	contact, err := model.Query[models.Contact]().Scope(tenancy.InCurrentFirm[models.Contact](r)).FromRoute(r, "id")
	if errors.Is(err, sql.ErrNoRows) {
		return models.Contact{}, httperr.NotFound()
	}

	return contact, err
}

func buildDetailPage(r *web.Request, contact models.Contact) (pages.ContactDetail, error) {
	member := tenancy.From(r)
	firmID, memberID := member.Firm.ID, member.Membership.ID
	assistedIDs, err := assistedOpportunityIDs(r, firmID, contact.ID, memberID)
	if err != nil {
		return pages.ContactDetail{}, err
	}
	legal := policies.CanPerformLegalTriage(r) || len(assistedIDs) > 0
	page := initDetailPage(r, member, contact, assistedIDs, legal)

	return fillDetailRelations(r, firmID, contact, memberID, legal, page)
}

func initDetailPage(r *web.Request, member *tenancy.Member, contact models.Contact, assistedIDs []int64, legal bool) pages.ContactDetail {
	canRevoke := tenancy.Can(r, policies.PermissionManageContacts)
	subject, desc := contactTriageText(contact, legal)

	return pages.ContactDetail{
		Firm: member.Firm, Contact: contact, CanManagePortal: tenancy.Can(r, models.PermissionManagePortal),
		Subject: subject, Description: desc, Consents: []pages.ContactConsentView{},
		CanRevoke: canRevoke, CanErase: policies.CanEraseContact(r),
		CanLogInteractions: len(assistedIDs) > 0 || (member.Membership.SupervisionKind == nil && canRevoke),
		LegalInteractions:  legal, IsSupervised: member.Membership.SupervisionKind != nil,
		AssistedIDs: assistedIDs, AssistantManagerID: member.Membership.ID,
		CanManageConflicts:   policies.CanManageConflicts(r),
		CanEditOpportunities: policies.CanPerformLegalTriage(r) && tenancy.Can(r, policies.PermissionManageFunnel),
		OpportunityMembers:   []crmfunnel.EligibleMember{}, ChecklistTemplates: []crmfunnel.ChecklistTemplateOption{},
	}
}

func fillDetailRelations(r *web.Request, firmID int64, contact models.Contact, memberID int64, legal bool, page pages.ContactDetail) (pages.ContactDetail, error) {
	var err error
	if page.Consents, err = loadConsents(r, firmID, contact.ID); err != nil {
		return page, err
	}
	if page.Interactions, err = loadTimeline(r, firmID, contact.ID, policies.CanPerformLegalTriage(r), memberID); err != nil {
		return page, err
	}
	if page.PortalAccess, err = findPortalAccess(r, firmID, contact.ID); err != nil {
		return page, err
	}
	if page.RetentionDue, err = crmretention.ForContact(r, firmID, contact.ID); err != nil {
		return page, err
	}

	return fillFunnelAndChecklists(r, firmID, contact.ID, page)
}

func fillFunnelAndChecklists(r *web.Request, firmID, contactID int64, page pages.ContactDetail) (pages.ContactDetail, error) {
	var err error
	if page.AssistantOptions, err = crmfunnel.AssistantOptions(r, firmID); err != nil {
		return page, err
	}
	if page.Opportunities, err = crmfunnel.ContactOpportunities(r, firmID, contactID); err != nil {
		return page, err
	}
	if page.CanEditOpportunities {
		if page.OpportunityMembers, err = crmfunnel.EligibleMembers(r, firmID); err != nil {
			return page, err
		}
	}

	return fillFollowUpsAndChecklists(r, firmID, contactID, page)
}

func fillFollowUpsAndChecklists(r *web.Request, firmID, contactID int64, page pages.ContactDetail) (pages.ContactDetail, error) {
	var err error
	if page.FollowUps, err = crmfunnel.ContactFollowUps(r, firmID, contactID); err != nil {
		return page, err
	}
	if page.Checklists, err = crmfunnel.ContactChecklists(r, firmID, contactID); err != nil {
		return page, err
	}
	if page.CanRevoke {
		page.ChecklistTemplates, err = crmfunnel.ChecklistTemplateOptions(r, firmID)
	}

	return page, err
}

func contactTriageText(c models.Contact, visible bool) (*string, *string) {
	if !visible {
		return nil, nil
	}
	var subject, desc *string
	if c.Subject != nil {
		v := c.Subject.Value
		subject = &v
	}
	if c.Description != nil {
		v := c.Description.Value
		desc = &v
	}

	return subject, desc
}

func assistedOpportunityIDs(r *web.Request, firmID, contactID, memberID int64) ([]int64, error) {
	ids, err := db.Select[int64](r, `SELECT id FROM opportunities
		WHERE firm_id = ? AND contact_id = ? AND assistant_membership_id = ?`, firmID, contactID, memberID)
	if ids == nil {
		ids = []int64{}
	}

	return ids, err
}

func loadConsents(r *web.Request, firmID, contactID int64) ([]pages.ContactConsentView, error) {
	out := []pages.ContactConsentView{}
	for _, purpose := range models.ConsentPurposes {
		c, err := crmcapture.Current(r, firmID, contactID, purpose)
		if err != nil {
			return nil, err
		}
		if c != nil {
			out = append(out, pages.ContactConsentView{Purpose: c.Purpose, Status: c.Status, RevokedAt: c.RevokedAt})
		}
	}

	return out, nil
}

func findPortalAccess(r *web.Request, firmID, contactID int64) (*models.PortalAccess, error) {
	row, err := model.Query[models.PortalAccess]().WhereEq("firm_id", firmID).WhereEq("contact_id", contactID).First(r)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}

	return &row, nil
}

type timelineRow struct {
	ID            int64     `db:"id"`
	Kind          string    `db:"kind"`
	Direction     string    `db:"direction"`
	Author        *string   `db:"author"`
	Channel       *string   `db:"channel"`
	OccurredAt    time.Time `db:"occurred_at"`
	Summary       *string   `db:"summary"`
	Granted       bool      `db:"granted"`
	CorrectsID    *int64    `db:"corrects_interaction_id"`
	Corrected     bool      `db:"corrected"`
	OpportunityID *int64    `db:"opportunity_id"`
}

const timelineAccessExpr = "(? OR entry.administrative OR EXISTS (SELECT 1 FROM opportunities AS opportunity WHERE opportunity.firm_id = entry.firm_id AND opportunity.id = entry.opportunity_id AND opportunity.assistant_membership_id = ?))"

func loadTimeline(r *web.Request, firmID, contactID int64, legalAccess bool, memberID int64) (*pagination.SimplePaginator[map[string]any], error) {
	enc, err := crypt.From(r)
	if err != nil {
		return nil, err
	}
	pager, err := db.Table("contact_interactions as entry").
		LeftJoin("users as author", "author.id", "=", "entry.author_user_id").
		WhereEq("entry.firm_id", firmID).WhereEq("entry.contact_id", contactID).
		Select("entry.id", "entry.kind", "entry.direction", "author.name as author", "entry.channel", "entry.occurred_at", "entry.corrects_interaction_id", "entry.opportunity_id").
		SelectRaw("CASE WHEN "+timelineAccessExpr+" THEN entry.summary END AS summary", legalAccess, memberID).
		SelectRaw(timelineAccessExpr+" AS granted", legalAccess, memberID).
		SelectRaw("EXISTS (SELECT 1 FROM contact_interactions AS c WHERE c.firm_id = entry.firm_id AND c.contact_id = entry.contact_id AND c.corrects_interaction_id = entry.id) AS corrected").
		OrderByDesc("entry.occurred_at").OrderByDesc("entry.id").SimplePaginate[timelineRow](r, r.Page(timelinePerPage))
	if err != nil {
		return nil, err
	}
	return pager.Map(func(row timelineRow) map[string]any { return mapTimelineRow(enc, row) }), nil
}

func mapTimelineRow(enc *crypt.Encrypter, row timelineRow) map[string]any {
	if !row.Granted {
		meta := map[string]any{"kind": row.Kind, "occurred_at": row.OccurredAt, "author": row.Author}
		if row.Channel != nil {
			meta["channel"] = *row.Channel
		}

		return meta
	}

	return map[string]any{
		"id": row.ID, "kind": row.Kind, "direction": row.Direction,
		"occurred_at": row.OccurredAt, "channel": row.Channel, "author": row.Author,
		"summary": decryptOptional(enc, row.Summary), "corrects_interaction_id": row.CorrectsID,
		"corrected": row.Corrected, "opportunity_id": row.OpportunityID,
	}
}

func decryptOptional(enc *crypt.Encrypter, payload *string) *string {
	if payload == nil {
		return nil
	}
	var dec crypt.Encrypted[string]
	if dec.Decrypt(enc, *payload) != nil {
		return nil
	}
	val := dec.Value

	return &val
}
