// Package crmfollowups serves the "Follow-ups pendentes" page and the
// completion and manual cancellation actions (#36, ADR 0024).
package crmfollowups

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"net/url"
	"strconv"

	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/pagination"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfollowups"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

const perPage = 25

// Filters validates the query string of GET /erp/crm/follow-ups.
type Filters struct {
	Status      *string `json:"status"`
	Responsible *string `json:"responsible"`
}

// Authorize checks contact-view access.
func (Filters) Authorize(r *web.Request) error { return auth.Authorize(r, policies.ViewContacts()) }

// Rules validates status and responsible filters.
func (f *Filters) Rules() validation.Rules {
	return validation.For(f,
		rule.Field(&f.Status, rule.In("open", "due", "pending", "done", "cancelled")),
		rule.Field(&f.Responsible, rule.Max(20)),
	)
}

// CompletionInput validates POST /erp/crm/follow-ups/{id}/completion.
type CompletionInput struct {
	OpenInteraction bool `json:"open_interaction"`
}

// Authorize passes authenticated requests; handler checks FollowUpPolicy.
func (CompletionInput) Authorize(r *web.Request) error { return auth.Authenticated(r) }

// Rules returns empty rules; OpenInteraction is an optional boolean.
func (c *CompletionInput) Rules() validation.Rules { return validation.For(c) }

// Index handles GET /erp/crm/follow-ups.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}
	f, err := r.Query[Filters]()
	if err != nil {
		return web.Fail(err)
	}
	page, err := buildIndexPage(r, f)
	if err != nil {
		return web.Fail(err)
	}

	inertia.EncryptHistory(r)
	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildIndexPage(r *web.Request, f Filters) (pages.FollowUps, error) {
	firm := *tenancy.CurrentFirm(r)
	member := tenancy.From(r)
	viewAll := policies.ViewAllFollowUps(r, models.CurrentUser(r))
	status, responsible := normalizeFilters(f, viewAll)
	pager, err := paginateFollowUps(r, firm.ID, member.Membership.ID, status, responsible)
	if err != nil {
		return pages.FollowUps{}, err
	}
	members, err := loadMembers(r, firm.ID, viewAll)
	if err != nil {
		return pages.FollowUps{}, err
	}

	return pages.FollowUps{
		Firm: firm, FollowUps: pager,
		Filters: pages.FollowUpFilters{Status: status, Responsible: responsible},
		ViewAll: viewAll, Members: members,
	}, nil
}

func normalizeFilters(f Filters, viewAll bool) (status, responsible string) {
	status = "open"
	if f.Status != nil && *f.Status != "" {
		status = *f.Status
	}
	if !viewAll {
		return status, "mine"
	}
	responsible = "all"
	if f.Responsible != nil && *f.Responsible != "" {
		responsible = *f.Responsible
	}

	return status, responsible
}

func loadMembers(ctx context.Context, firmID int64, viewAll bool) ([]crmfunnel.EligibleMember, error) {
	if !viewAll {
		return []crmfunnel.EligibleMember{}, nil
	}

	return crmfunnel.EligibleMembers(ctx, firmID)
}

func paginateFollowUps(r *web.Request, firmID, me int64, status, responsible string) (*pagination.Paginator[crmfunnel.FollowUpRow], error) {
	q := baseQuery(firmID)
	q = applyStatusFilter(q, status)
	q = applyResponsibleFilter(q, me, responsible)
	pager, err := q.OrderByRaw("CASE follow_up.status WHEN 'due' THEN 0 WHEN 'pending' THEN 1 ELSE 2 END ASC").
		OrderBy("follow_up.due_on").OrderBy("follow_up.id").
		Paginate[crmfunnel.FollowUpRow](r, r.Page(perPage))
	if err != nil {
		return nil, err
	}
	query := url.Values{"status": {status}, "responsible": {responsible}}

	return pager.Appends(query).Map(func(row crmfunnel.FollowUpRow) crmfunnel.FollowUpRow {
		return crmfunnel.FlagFollowUp(r, row)
	}), nil
}

func baseQuery(firmID int64) *db.Query {
	return db.Table("follow_ups AS follow_up").
		Join("contacts AS contact", "contact.id", "=", "follow_up.contact_id").
		Join("opportunities AS opportunity", "opportunity.id", "=", "follow_up.opportunity_id").
		LeftJoin("firm_user AS member", "member.id", "=", "follow_up.responsible_member_id").
		LeftJoin("users AS responsible", "responsible.id", "=", "member.user_id").
		LeftJoin("users AS done_by", "done_by.id", "=", "follow_up.done_by_id").
		WhereEq("follow_up.firm_id", firmID).
		WhereRaw("contact.firm_id = follow_up.firm_id AND opportunity.firm_id = follow_up.firm_id").
		WhereRaw("(member.firm_id IS NULL OR member.firm_id = follow_up.firm_id)").
		Select(
			"opportunity.assistant_membership_id", "follow_up.id", "follow_up.opportunity_id",
			"follow_up.contact_id", "contact.name AS contact_name", "opportunity.title AS opportunity_title",
			"follow_up.sequence", "follow_up.due_on", "follow_up.status", "follow_up.cancel_reason",
			"follow_up.responsible_member_id", "responsible.name AS responsible_name",
			"follow_up.done_at", "done_by.name AS done_by_name",
		)
}

func applyStatusFilter(q *db.Query, status string) *db.Query {
	if status == "open" {
		return q.WhereIn("follow_up.status", []string{"pending", "due"})
	}

	return q.WhereEq("follow_up.status", status)
}

func applyResponsibleFilter(q *db.Query, me int64, responsible string) *db.Query {
	switch responsible {
	case "all":
		return q
	case "mine":
		return q.WhereRaw("(follow_up.responsible_member_id = ? OR opportunity.assistant_membership_id = ?)", me, me)
	case "unassigned":
		return q.WhereNull("follow_up.responsible_member_id")
	case "mine_or_unassigned":
		return q.WhereRaw("(follow_up.responsible_member_id = ? OR follow_up.responsible_member_id IS NULL)", me)
	default:
		memberID, err := strconv.ParseInt(responsible, 10, 64)
		if err != nil {
			return q.WhereRaw("FALSE")
		}
		return q.WhereEq("follow_up.responsible_member_id", memberID)
	}
}

// Complete handles POST /erp/crm/follow-ups/{id}/completion.
func Complete(r *web.Request) *web.Response {
	firmID := tenancy.FirmID(r)
	fu, err := authorizeHandle(r, firmID)
	if err != nil {
		return web.Fail(err)
	}
	input, err := r.Validate[CompletionInput]()
	if err != nil {
		return web.Fail(err)
	}
	if err := markDone(r, firmID, fu.ID); err != nil {
		return web.Fail(err)
	}
	if input.OpenInteraction {
		return web.Redirect(fmt.Sprintf("/erp/crm/contacts/%d?registrar=interacao", fu.ContactID))
	}

	return web.Back()
}

// Cancel handles POST /erp/crm/follow-ups/{id}/cancellation.
func Cancel(r *web.Request) *web.Response {
	firmID := tenancy.FirmID(r)
	fu, err := authorizeHandle(r, firmID)
	if err != nil {
		return web.Fail(err)
	}
	if err := cancelManual(r, firmID, fu.ID); err != nil {
		return web.Fail(err)
	}

	return web.Back()
}

func authorizeHandle(r *web.Request, firmID int64) (models.FollowUp, error) {
	id, err := r.PathInt("id")
	if err != nil {
		return models.FollowUp{}, httperr.NotFound()
	}
	fu, err := findFollowUp(r, firmID, id)
	if err != nil {
		return models.FollowUp{}, err
	}
	opp, err := findOpportunity(r, firmID, fu.OpportunityID)
	if err != nil {
		return models.FollowUp{}, err
	}

	return fu, auth.Authorize(r, policies.HandleFollowUp(&fu, &opp))
}

func findFollowUp(ctx context.Context, firmID, id int64) (models.FollowUp, error) {
	fu, err := model.Query[models.FollowUp]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.FollowUp{}, httperr.NotFound()
	}

	return fu, err
}

func findOpportunity(ctx context.Context, firmID, id int64) (models.Opportunity, error) {
	opp, err := model.Query[models.Opportunity]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Opportunity{}, httperr.NotFound()
	}

	return opp, err
}

func lockOpen(ctx context.Context, r *web.Request, firmID, id int64) (models.FollowUp, error) {
	fu, err := findFollowUp(ctx, firmID, id)
	if err != nil {
		return models.FollowUp{}, err
	}
	opp, err := lockOpportunity(ctx, firmID, fu.OpportunityID)
	if err != nil {
		return models.FollowUp{}, err
	}
	locked, err := db.SelectOne[models.FollowUp](ctx,
		"SELECT * FROM follow_ups WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return models.FollowUp{}, httperr.NotFound()
	}
	if err != nil {
		return models.FollowUp{}, err
	}

	return checkLockedFollowUp(r, locked, opp)
}

func checkLockedFollowUp(r *web.Request, locked models.FollowUp, opp models.Opportunity) (models.FollowUp, error) {
	if err := auth.Authorize(r, policies.HandleFollowUp(&locked, &opp)); err != nil {
		return models.FollowUp{}, err
	}
	if locked.Status != models.FollowUpPending && locked.Status != models.FollowUpDue {
		return models.FollowUp{}, httperr.Field("follow_up", "Este follow-up já foi concluído ou cancelado.")
	}

	return locked, nil
}

func lockOpportunity(ctx context.Context, firmID, id int64) (models.Opportunity, error) {
	opp, err := db.SelectOne[models.Opportunity](ctx,
		"SELECT * FROM opportunities WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Opportunity{}, httperr.NotFound()
	}

	return opp, err
}

func markDone(r *web.Request, firmID, id int64) error {
	userID := models.CurrentUser(r).ID
	return db.Transaction(r, func(ctx context.Context) error {
		locked, err := lockOpen(ctx, r, firmID, id)
		if err != nil {
			return err
		}
		if _, err := db.Exec(ctx,
			"UPDATE follow_ups SET status = 'done', done_by_id = ?, done_at = now(), updated_at = now() WHERE firm_id = ? AND id = ?",
			userID, firmID, id); err != nil {
			return err
		}
		_, err = models.RecordActivity(ctx, models.Activity{
			FirmID: &firmID, UserID: &userID, Action: "follow_up.done",
			SubjectType: crmfollowups.SubjectType, SubjectID: &id,
			Metadata: map[string]any{"opportunity_id": locked.OpportunityID, "contact_id": locked.ContactID, "sequence": locked.Sequence},
		})
		return err
	})
}

func cancelManual(r *web.Request, firmID, id int64) error {
	userID := models.CurrentUser(r).ID
	return db.Transaction(r, func(ctx context.Context) error {
		if _, err := lockOpen(ctx, r, firmID, id); err != nil {
			return err
		}
		_, err := crmfollowups.CancelOpen(ctx, firmID, crmfollowups.Scope{FollowUpID: id}, crmfollowups.CancelManual, &userID)
		return err
	})
}
