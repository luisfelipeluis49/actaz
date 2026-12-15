package crmcapture

import (
	"context"
	"strconv"
	"time"

	"go.laravel.com/db"
)

// InboxFilters holds the query parameters for listing capture inbox entries.
type InboxFilters struct {
	Channel                *string
	Status                 *string
	Assigned               *string
	PotentialDuplicateOnly bool
	NeedsHumanReplyOnly    bool
}

// InboxItem is one row rendered on the channel capture inbox page.
type InboxItem struct {
	ID                    int64   `json:"id"`
	ContactID             int64   `json:"contact_id"`
	ContactName           string  `json:"contact_name"`
	ContactType           string  `json:"contact_type"`
	InteractionID         *int64  `json:"interaction_id"`
	Channel               string  `json:"channel"`
	EntryPoint            *string `json:"entry_point"`
	WhatsappThreadID      *int64  `json:"whatsapp_thread_id"`
	PortalRequirementID   *int64  `json:"portal_requirement_id"`
	PortalCaseID          *int64  `json:"portal_case_id"`
	Status                string  `json:"status"`
	AssignedUserID        *int64  `json:"assigned_user_id"`
	AssignedUserName      *string `json:"assigned_user_name"`
	AssignedAt            *int64  `json:"assigned_at"`
	HandledByUserID       *int64  `json:"handled_by_user_id"`
	HandledByUserName     *string `json:"handled_by_user_name"`
	HandledAt             *int64  `json:"handled_at"`
	PotentialDuplicate    bool    `json:"potential_duplicate"`
	DuplicateCandidateIDs []int64 `json:"duplicate_candidate_ids"`
	NeedsHumanReply       bool    `json:"needs_human_reply"`
	MatchedBy             *string `json:"matched_by"`
	Revision              int64   `json:"revision"`
	CapturedAt            int64   `json:"captured_at"`
}

// FirmMemberOption is an active firm member selectable as an inbox assignee.
type FirmMemberOption struct {
	UserID int64  `json:"user_id" db:"user_id"`
	Name   string `json:"name" db:"name"`
}

type inboxJoinRow struct {
	ID                    int64            `db:"id"`
	ContactID             int64            `db:"contact_id"`
	ContactName           string           `db:"contact_name"`
	ContactType           string           `db:"contact_type"`
	InteractionID         *int64           `db:"interaction_id"`
	Channel               string           `db:"channel"`
	EntryPoint            *string          `db:"entry_point"`
	WhatsappThreadID      *int64           `db:"whatsapp_thread_id"`
	PortalRequirementID   *int64           `db:"portal_requirement_id"`
	PortalCaseID          *int64           `db:"portal_case_id"`
	Status                string           `db:"status"`
	AssignedUserID        *int64           `db:"assigned_user_id"`
	AssignedUserName      *string          `db:"assigned_user_name"`
	AssignedAt            *time.Time       `db:"assigned_at"`
	HandledByUserID       *int64           `db:"handled_by_user_id"`
	HandledByUserName     *string          `db:"handled_by_user_name"`
	HandledAt             *time.Time       `db:"handled_at"`
	PotentialDuplicate    bool             `db:"potential_duplicate"`
	DuplicateCandidateIDs db.JSON[[]int64] `db:"duplicate_candidate_ids"`
	NeedsHumanReply       bool             `db:"needs_human_reply"`
	MatchedBy             *string          `db:"matched_by"`
	Revision              int64            `db:"revision"`
	CapturedAt            time.Time        `db:"captured_at"`
}

// ListEntries returns up to 100 inbox entries matching filters for a firm.
func ListEntries(ctx context.Context, firmID int64, filters InboxFilters, currentUserID int64) ([]InboxItem, error) {
	assignedID, unassignedOnly := parseAssignedFilter(filters.Assigned, currentUserID)
	rows, err := db.Select[inboxJoinRow](ctx, inboxSelectSQL,
		firmID, filters.Channel, filters.Channel, filters.Status, filters.Status,
		unassignedOnly, assignedID, assignedID,
		filters.PotentialDuplicateOnly, filters.NeedsHumanReplyOnly)
	if err != nil {
		return nil, err
	}

	out := make([]InboxItem, 0, len(rows))
	for _, r := range rows {
		out = append(out, r.toItem())
	}

	return out, nil
}

const inboxSelectSQL = `SELECT e.id, e.contact_id, c.name AS contact_name, c.contact_type,
       e.interaction_id, e.channel, e.entry_point, e.whatsapp_thread_id,
       e.portal_requirement_id, dr.legal_case_id AS portal_case_id,
       e.status, e.assigned_user_id, au.name AS assigned_user_name, e.assigned_at,
       e.handled_by_user_id, hu.name AS handled_by_user_name, e.handled_at,
       e.potential_duplicate, e.duplicate_candidate_ids, e.needs_human_reply,
       e.matched_by, e.revision, e.captured_at
FROM channel_capture_entries e
JOIN contacts c ON c.firm_id = e.firm_id AND c.id = e.contact_id
LEFT JOIN document_requirements dr ON dr.firm_id = e.firm_id AND dr.id = e.portal_requirement_id
LEFT JOIN users au ON au.id = e.assigned_user_id
LEFT JOIN users hu ON hu.id = e.handled_by_user_id
WHERE e.firm_id = ?
  AND c.anonymized_at IS NULL
  AND (?::text IS NULL OR e.channel = ?)
  AND (?::text IS NULL OR e.status = ?)
  AND (NOT ? OR e.assigned_user_id IS NULL)
  AND (?::bigint IS NULL OR e.assigned_user_id = ?)
  AND (NOT ? OR e.potential_duplicate = TRUE)
  AND (NOT ? OR e.needs_human_reply = TRUE)
ORDER BY e.captured_at DESC, e.id DESC
LIMIT 100`

func parseAssignedFilter(assigned *string, currentUserID int64) (*int64, bool) {
	if assigned == nil || *assigned == "" {
		return nil, false
	}
	if *assigned == "unassigned" {
		return nil, true
	}
	if *assigned == "me" {
		return &currentUserID, false
	}
	if id, err := strconv.ParseInt(*assigned, 10, 64); err == nil {
		return &id, false
	}

	return nil, false
}

func (r inboxJoinRow) toItem() InboxItem {
	dups := r.DuplicateCandidateIDs.V
	if dups == nil {
		dups = []int64{}
	}

	return InboxItem{
		ID: r.ID, ContactID: r.ContactID, ContactName: r.ContactName, ContactType: r.ContactType,
		InteractionID: r.InteractionID, Channel: r.Channel, EntryPoint: r.EntryPoint,
		WhatsappThreadID: r.WhatsappThreadID, PortalRequirementID: r.PortalRequirementID, PortalCaseID: r.PortalCaseID,
		Status: r.Status, AssignedUserID: r.AssignedUserID, AssignedUserName: r.AssignedUserName,
		AssignedAt: unixPtr(r.AssignedAt), HandledByUserID: r.HandledByUserID, HandledByUserName: r.HandledByUserName,
		HandledAt: unixPtr(r.HandledAt), PotentialDuplicate: r.PotentialDuplicate, DuplicateCandidateIDs: dups,
		NeedsHumanReply: r.NeedsHumanReply, MatchedBy: r.MatchedBy, Revision: r.Revision, CapturedAt: r.CapturedAt.Unix(),
	}
}

func unixPtr(t *time.Time) *int64 {
	if t == nil {
		return nil
	}
	v := t.Unix()

	return &v
}

// ListMembers returns active firm members for the inbox assignee dropdown.
func ListMembers(ctx context.Context, firmID int64) ([]FirmMemberOption, error) {
	rows, err := db.Select[FirmMemberOption](ctx, `SELECT u.id AS user_id, u.name
FROM firm_user fu
JOIN users u ON u.id = fu.user_id
WHERE fu.firm_id = ? AND fu.active
ORDER BY u.name ASC, u.id ASC`, firmID)
	if err != nil {
		return nil, err
	}
	if rows == nil {
		return []FirmMemberOption{}, nil
	}

	return rows, nil
}
