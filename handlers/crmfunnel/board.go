// Package crmfunnel serves the CRM Kanban funnel board, stage settings, and
// opportunity mutations.
package crmfunnel

import (
	"go.laravel.com/auth"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/model"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/http/pages"
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmfunnel"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// BoardPath is the canonical CRM funnel route.
const BoardPath = "/erp/crm/funil"

const recentOutcomeDays = 90

// Index renders Erp/Crm/Funnel with stages, recent cards, and older outcome counts.
func Index(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewContacts()); err != nil {
		return web.Fail(err)
	}
	page, err := buildBoardPage(r)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return pages.Render(r, page).WithHeader("Cache-Control", "private, no-store")
}

func buildBoardPage(r *web.Request) (pages.Funnel, error) {
	member := tenancy.From(r)
	firmID := member.Firm.ID
	stages, err := loadStages(r, firmID)
	if err != nil {
		return pages.Funnel{}, err
	}
	cards, err := loadBoardCards(r, firmID)
	if err != nil {
		return pages.Funnel{}, err
	}

	return completeBoardPage(r, member, stages, cards)
}

func completeBoardPage(r *web.Request, member *tenancy.Member, stages []models.FunnelStage, cards []pages.FunnelCard) (pages.Funnel, error) {
	older, err := loadOlderOutcomes(r, member.Firm.ID)
	if err != nil {
		return pages.Funnel{}, err
	}
	members, err := crmfunnel.EligibleMembers(r, member.Firm.ID)
	if err != nil {
		return pages.Funnel{}, err
	}
	admin := member.Profile.Name == models.ProfileAdministrator

	return pages.Funnel{
		Firm: member.Firm, Stages: stages, Opportunities: cards, OlderOutcomes: older,
		RecentOutcomeDays: recentOutcomeDays, Members: members,
		CanManageConflicts: policies.CanManageConflicts(r),
		CanMove:            member.Membership.SupervisionKind == nil && tenancy.Can(r, policies.PermissionManageFunnel),
		AssistantMemberID:  member.Membership.ID, CanPerformLegalTriage: policies.CanPerformLegalTriage(r),
		CanManageStages: admin && tenancy.Can(r, policies.PermissionManageFunnel), CanManageProposalSettings: admin,
	}, nil
}

func loadStages(r *web.Request, firmID int64) ([]models.FunnelStage, error) {
	rows, err := model.Query[models.FunnelStage]().WhereEq("firm_id", firmID).
		OrderByRaw("CASE kind WHEN 'open' THEN 0 WHEN 'won' THEN 1 ELSE 2 END ASC").
		OrderBy("position").Get(r)
	if rows == nil {
		rows = []models.FunnelStage{}
	}

	return rows, err
}

func loadBoardCards(r *web.Request, firmID int64) ([]pages.FunnelCard, error) {
	rows, err := db.Select[pages.FunnelCard](r, boardCardsSQL, firmID, recentOutcomeDays)
	if rows == nil {
		rows = []pages.FunnelCard{}
	}

	return rows, err
}

const boardCardsSQL = `SELECT opportunity.id, opportunity.contact_id, contact.name AS contact_name,
	opportunity.title, opportunity.stage_id, opportunity.practice_area,
	opportunity.responsible_member_id, opportunity.assistant_membership_id,
	responsible.name AS responsible_name,
	((now() AT TIME ZONE 'America/Sao_Paulo')::date - (opportunity.created_at AT TIME ZONE 'America/Sao_Paulo')::date)::int AS age_days,
	(SELECT min(follow_up.due_on) FROM follow_ups AS follow_up
	 WHERE follow_up.firm_id = opportunity.firm_id AND follow_up.opportunity_id = opportunity.id
	   AND follow_up.status IN ('pending', 'due')) AS next_follow_up_on,
	EXISTS (SELECT 1 FROM follow_ups AS follow_up
	 WHERE follow_up.firm_id = opportunity.firm_id AND follow_up.opportunity_id = opportunity.id
	   AND follow_up.status = 'due') AS follow_up_due,
	(SELECT count(*) FROM intake_checklists AS checklist
	 JOIN intake_checklist_items AS item ON item.firm_id = checklist.firm_id AND item.checklist_id = checklist.id
	 WHERE checklist.firm_id = opportunity.firm_id AND checklist.opportunity_id = opportunity.id
	   AND item.required AND item.status = 'pendente') AS required_checklist_pending_count
FROM opportunities AS opportunity
JOIN contacts AS contact ON contact.firm_id = opportunity.firm_id AND contact.id = opportunity.contact_id
LEFT JOIN firm_user AS member ON member.firm_id = opportunity.firm_id AND member.id = opportunity.responsible_member_id
LEFT JOIN users AS responsible ON responsible.id = member.user_id
WHERE opportunity.firm_id = ?
  AND (opportunity.status = 'open' OR COALESCE(opportunity.won_at, opportunity.lost_at) >= now() - make_interval(days => ?::int))
ORDER BY opportunity.created_at DESC, opportunity.id DESC`

func loadOlderOutcomes(r *web.Request, firmID int64) ([]pages.OlderOutcomes, error) {
	rows, err := db.Select[pages.OlderOutcomes](r, `SELECT stage_id, practice_area, responsible_member_id, count(*) AS count
		FROM opportunities
		WHERE firm_id = ? AND status <> 'open'
		  AND COALESCE(won_at, lost_at) < now() - make_interval(days => ?::int)
		GROUP BY stage_id, practice_area, responsible_member_id
		ORDER BY stage_id, practice_area, responsible_member_id NULLS FIRST`, firmID, recentOutcomeDays)
	if rows == nil {
		rows = []pages.OlderOutcomes{}
	}

	return rows, err
}
