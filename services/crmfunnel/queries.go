package crmfunnel

import (
	"context"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

// EligibleMember is an active Administrator or AutonomousLawyer in the firm.
type EligibleMember struct {
	ID   int64  `json:"id" db:"id"`
	Name string `json:"name" db:"name"`
}

// EligibleMembers returns active lawyers eligible for opportunity assignment.
func EligibleMembers(ctx context.Context, firmID int64) ([]EligibleMember, error) {
	rows, err := db.Select[EligibleMember](ctx, `SELECT member.id, users.name FROM firm_user AS member
		JOIN profiles ON profiles.id = member.profile_id
		JOIN users ON users.id = member.user_id
		WHERE member.firm_id = ? AND member.active AND profiles.name IN ('Administrator', 'AutonomousLawyer')
		ORDER BY users.name, member.id`, firmID)
	if rows == nil {
		rows = []EligibleMember{}
	}

	return rows, err
}

// AssistantOption is an active supervised member selectable as an assistant.
type AssistantOption struct {
	ID                     int64  `json:"id" db:"id"`
	Name                   string `json:"name" db:"name"`
	SupervisorMembershipID int64  `json:"supervisor_membership_id" db:"supervisor_membership_id"`
}

// AssistantOptions returns supervised members the viewer may assign, or nil.
func AssistantOptions(ctx context.Context, firmID int64) (*[]AssistantOption, error) {
	filter, ok := assistantSupervisorFilter(tenancy.From(ctx))
	if !ok {
		return nil, nil
	}
	rows, err := db.Select[AssistantOption](ctx, `SELECT member.id, users.name, member.supervisor_membership_id
		FROM firm_user AS member JOIN users ON users.id = member.user_id
		WHERE member.firm_id = ? AND member.active AND member.removed_at IS NULL
		  AND member.supervision_kind IS NOT NULL AND member.supervisor_membership_id IS NOT NULL
		  AND (?::bigint IS NULL OR member.supervisor_membership_id = ?::bigint)
		ORDER BY users.name, member.id`, firmID, filter, filter)
	if err != nil {
		return nil, err
	}
	if rows == nil {
		rows = []AssistantOption{}
	}
	return &rows, nil
}

func assistantSupervisorFilter(member *tenancy.Member) (*int64, bool) {
	if member == nil {
		return nil, false
	}
	switch member.Profile.Name {
	case models.ProfileAdministrator:
		return nil, true
	case models.ProfileAutonomousLawyer:
		return &member.Membership.ID, true
	default:
		return nil, false
	}
}

// ContactOpportunity is one opportunity belonging to a contact.
type ContactOpportunity struct {
	ID                    int64   `json:"id" db:"id"`
	Title                 string  `json:"title" db:"title"`
	PracticeArea          string  `json:"practice_area" db:"practice_area"`
	ResponsibleMemberID   *int64  `json:"responsible_member_id" db:"responsible_member_id"`
	AssistantMembershipID *int64  `json:"assistant_membership_id" db:"assistant_membership_id"`
	ResponsibleName       *string `json:"responsible_name" db:"responsible_name"`
	Status                string  `json:"status" db:"status"`
	LossReason            *string `json:"loss_reason" db:"loss_reason"`
	StageName             string  `json:"stage_name" db:"stage_name"`
}

// ContactOpportunities lists a contact's opportunities newest first.
func ContactOpportunities(ctx context.Context, firmID, contactID int64) ([]ContactOpportunity, error) {
	rows, err := db.Select[ContactOpportunity](ctx, `SELECT opportunity.id, opportunity.title, opportunity.practice_area,
		opportunity.responsible_member_id, opportunity.assistant_membership_id, responsible.name AS responsible_name,
		opportunity.status, opportunity.loss_reason, stage.name AS stage_name
		FROM opportunities AS opportunity
		JOIN funnel_stages AS stage ON stage.firm_id = opportunity.firm_id AND stage.id = opportunity.stage_id
		LEFT JOIN firm_user AS member ON member.firm_id = opportunity.firm_id AND member.id = opportunity.responsible_member_id
		LEFT JOIN users AS responsible ON responsible.id = member.user_id
		WHERE opportunity.firm_id = ? AND opportunity.contact_id = ?
		ORDER BY opportunity.created_at DESC, opportunity.id DESC`, firmID, contactID)
	if rows == nil {
		rows = []ContactOpportunity{}
	}

	return rows, err
}

// FollowUpRow is one follow-up row with its can_handle permission flag.
type FollowUpRow struct {
	AssistantMembershipID *int64     `json:"assistant_membership_id" db:"assistant_membership_id"`
	ID                    int64      `json:"id" db:"id"`
	OpportunityID         int64      `json:"opportunity_id" db:"opportunity_id"`
	ContactID             int64      `json:"contact_id" db:"contact_id"`
	ContactName           string     `json:"contact_name" db:"contact_name"`
	OpportunityTitle      string     `json:"opportunity_title" db:"opportunity_title"`
	Sequence              int        `json:"sequence" db:"sequence"`
	DueOn                 date.Date  `json:"due_on" db:"due_on"`
	Status                string     `json:"status" db:"status"`
	CancelReason          *string    `json:"cancel_reason" db:"cancel_reason"`
	ResponsibleMemberID   *int64     `json:"responsible_member_id" db:"responsible_member_id"`
	ResponsibleName       *string    `json:"responsible_name" db:"responsible_name"`
	DoneAt                *time.Time `json:"done_at" db:"done_at"`
	DoneByName            *string    `json:"done_by_name" db:"done_by_name"`
	CanHandle             bool       `json:"can_handle" db:"-"`
}

const contactFollowUpsSQL = `SELECT opportunity.assistant_membership_id, follow_up.id,
	follow_up.opportunity_id, follow_up.contact_id, contact.name AS contact_name, opportunity.title AS opportunity_title,
	follow_up.sequence, follow_up.due_on, follow_up.status, follow_up.cancel_reason,
	follow_up.responsible_member_id, responsible.name AS responsible_name, follow_up.done_at, done_by.name AS done_by_name
	FROM follow_ups AS follow_up
	JOIN contacts AS contact ON contact.firm_id = follow_up.firm_id AND contact.id = follow_up.contact_id
	JOIN opportunities AS opportunity ON opportunity.firm_id = follow_up.firm_id AND opportunity.id = follow_up.opportunity_id
	LEFT JOIN firm_user AS member ON member.firm_id = follow_up.firm_id AND member.id = follow_up.responsible_member_id
	LEFT JOIN users AS responsible ON responsible.id = member.user_id
	LEFT JOIN users AS done_by ON done_by.id = follow_up.done_by_id
	WHERE follow_up.firm_id = ? AND follow_up.contact_id = ?
	ORDER BY follow_up.opportunity_id DESC, follow_up.sequence ASC`

// ContactFollowUps lists all follow-ups of a contact with handling flags.
func ContactFollowUps(ctx context.Context, firmID, contactID int64) ([]FollowUpRow, error) {
	rows, err := db.Select[FollowUpRow](ctx, contactFollowUpsSQL, firmID, contactID)
	if err != nil {
		return nil, err
	}
	if rows == nil {
		rows = []FollowUpRow{}
	}
	flagFollowUps(ctx, rows)
	return rows, nil
}

func flagFollowUps(ctx context.Context, rows []FollowUpRow) {
	for i := range rows {
		rows[i] = FlagFollowUp(ctx, rows[i])
	}
}

// FlagFollowUp hides sealed case-link reasons and sets the viewer's can_handle flag.
func FlagFollowUp(ctx context.Context, row FollowUpRow) FollowUpRow {
	if row.CancelReason != nil && *row.CancelReason == "case_opened" {
		row.CancelReason = nil
	}
	open := row.Status == "pending" || row.Status == "due"
	row.CanHandle = open && canHandleFollowUp(ctx, row.ResponsibleMemberID, row.AssistantMembershipID)

	return row
}

func canHandleFollowUp(ctx context.Context, responsibleID, assistantID *int64) bool {
	member := tenancy.From(ctx)
	if member == nil {
		return false
	}
	if member.Profile.Name == models.ProfileSupervisedLawyer && tenancy.Can(ctx, policies.PermissionViewContacts) {
		return assistantID != nil && *assistantID == member.Membership.ID
	}
	if !tenancy.Can(ctx, policies.PermissionManageContacts) {
		return false
	}
	if member.Profile.Name == models.ProfileAdministrator {
		return true
	}

	return member.Profile.Name == models.ProfileAutonomousLawyer && responsibleID != nil && *responsibleID == member.Membership.ID
}

// PendingChecklistItem is a required checklist item still pending on win.
type PendingChecklistItem struct {
	ID        int64  `json:"id" db:"id"`
	Checklist string `json:"checklist" db:"checklist"`
	Label     string `json:"label" db:"label"`
}

// RequiredPendingChecklistItems returns required pending items for opportunity.
func RequiredPendingChecklistItems(ctx context.Context, firmID, opportunityID int64) ([]PendingChecklistItem, error) {
	rows, err := db.Select[PendingChecklistItem](ctx, `SELECT item.id, checklist.name AS checklist, item.label
		FROM intake_checklists AS checklist
		JOIN intake_checklist_items AS item ON item.firm_id = checklist.firm_id AND item.checklist_id = checklist.id
		WHERE checklist.firm_id = ? AND checklist.opportunity_id = ? AND item.required AND item.status = 'pendente'
		ORDER BY checklist.id, item.position`, firmID, opportunityID)
	if rows == nil {
		rows = []PendingChecklistItem{}
	}

	return rows, err
}
