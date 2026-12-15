package models

import (
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/deadlines"
)

// The deadline permissions.
const (
	// PermissionDeadlinesDoubleCheck reviews a filing and completes the deadline.
	PermissionDeadlinesDoubleCheck = "law.deadlines.double_check"
)

// WorkflowStatus is where a deadline stands in the work workflow (#29, ADR 0015).
type WorkflowStatus string

// The workflow statuses, in order.
const (
	// WorkflowTriage waits for a manager to assign a lawyer.
	WorkflowTriage     WorkflowStatus = "triage"
	WorkflowAssigned   WorkflowStatus = "assigned"
	WorkflowInProgress WorkflowStatus = "in_progress"
	// WorkflowFiled is filed in court with a proof and waits for the double-check.
	WorkflowFiled WorkflowStatus = "filed"
	// WorkflowCompleted was double-checked by a second user.
	WorkflowCompleted WorkflowStatus = "completed"
)

// InitialWorkflow is the status a new deadline starts in.
func InitialWorkflow(assigneeID *int64) WorkflowStatus {
	if assigneeID != nil {
		return WorkflowAssigned
	}

	return WorkflowTriage
}

// Deadline is a procedural or substantive deadline of a case. The engine inputs
// are stored beside the dates so a calendar change can recompute it.
type Deadline struct {
	ID                   int64                           `json:"id"`
	FirmID               int64                           `json:"firm_id"`
	LegalCaseID          int64                           `json:"legal_case_id"`
	AssigneeID           *int64                          `json:"assignee_id"`
	WorkflowStatus       *WorkflowStatus                 `json:"workflow_status"`
	Kind                 string                          `json:"kind"`
	Title                string                          `json:"title"`
	AvailabilityDate     *date.Date                      `json:"availability_date"`
	PublicationDate      *date.Date                      `json:"publication_date"`
	SoftDeadline         date.Date                       `json:"soft_deadline"`
	FatalDeadline        date.Date                       `json:"fatal_deadline"`
	CompletedAt          *time.Time                      `json:"completed_at"`
	CancelledAt          *time.Time                      `json:"cancelled_at"`
	CancelledByID        *int64                          `json:"cancelled_by_id"`
	CancellationReason   *string                         `json:"cancellation_reason"`
	TriggerKind          *deadlines.TriggerKind          `json:"trigger_kind"`
	TriggerDate          *date.Date                      `json:"trigger_date"`
	Length               *int                            `json:"length"`
	Unit                 *deadlines.LengthUnit           `json:"unit"`
	DoubledReason        *deadlines.DoubledReason        `json:"doubled_reason"`
	SubstantiveNature    *deadlines.Nature               `json:"substantive_nature"`
	CourtRef             *string                         `json:"court_ref"`
	AlternateTriggerKind *deadlines.TriggerKind          `json:"alternate_trigger_kind"`
	AlternateTriggerDate *date.Date                      `json:"alternate_trigger_date"`
	Calculation          *db.JSON[deadlines.Calculation] `json:"calculation"`
	SoftOffsetDays       int                             `json:"soft_offset_days" db:",default"`
	PortalVisible        bool                            `json:"portal_visible" db:",default"`
	CreatedAt            time.Time                       `json:"created_at"`
	UpdatedAt            time.Time                       `json:"updated_at"`
}

// TableName is the plural table's real name.
func (Deadline) TableName() string { return "deadlines" }

// Workflow is the workflow status, also for rows whose column is NULL:
// completed when completed_at is set, else assigned with an assignee, else triage.
func (d Deadline) Workflow() WorkflowStatus {
	if d.CompletedAt != nil {
		return WorkflowCompleted
	}
	if d.WorkflowStatus != nil {
		return *d.WorkflowStatus
	}

	return InitialWorkflow(d.AssigneeID)
}

// IsOpen is a deadline neither completed nor cancelled.
func (d Deadline) IsOpen() bool { return d.CompletedAt == nil && d.CancelledAt == nil }

// The review statuses.
const (
	ReviewPending    = "pending"
	ReviewAccepted   = "accepted"
	ReviewDismissed  = "dismissed"
	ReviewSuperseded = "superseded"
)

// DeadlineReview is a proposed new fatal date after a calendar change. A fatal
// date never changes silently: a user with law.cases.manage accepts or
// dismisses it (ADR 0012).
type DeadlineReview struct {
	ID                      int64                          `json:"id"`
	FirmID                  int64                          `json:"firm_id"`
	DeadlineID              int64                          `json:"deadline_id"`
	CalendarEntryID         *int64                         `json:"calendar_entry_id"`
	Status                  string                         `json:"status" db:",default"`
	PreviousFatalDeadline   date.Date                      `json:"previous_fatal_deadline"`
	ProposedFatalDeadline   date.Date                      `json:"proposed_fatal_deadline"`
	PreviousSoftDeadline    date.Date                      `json:"previous_soft_deadline"`
	ProposedSoftDeadline    date.Date                      `json:"proposed_soft_deadline"`
	ProposedPublicationDate *date.Date                     `json:"proposed_publication_date"`
	Reason                  string                         `json:"reason"`
	ProposedCalculation     db.JSON[deadlines.Calculation] `json:"proposed_calculation"`
	ResolvedByID            *int64                         `json:"resolved_by_id"`
	ResolvedAt              *time.Time                     `json:"resolved_at"`
	CreatedAt               time.Time                      `json:"created_at"`
	UpdatedAt               time.Time                      `json:"updated_at"`
}

// TableName is the plural table's real name.
func (DeadlineReview) TableName() string { return "deadline_reviews" }

// WorkflowAction is a step of the work workflow.
type WorkflowAction string

// The workflow actions.
const (
	ActionAssign  WorkflowAction = "assign"
	ActionStart   WorkflowAction = "start"
	ActionFile    WorkflowAction = "file"
	ActionApprove WorkflowAction = "approve"
	ActionReturn  WorkflowAction = "return"
)

// Label is the pt-BR name of the status.
func (s WorkflowStatus) Label() string {
	return map[WorkflowStatus]string{
		WorkflowTriage: "Em triagem", WorkflowAssigned: "Atribuído", WorkflowInProgress: "Em andamento",
		WorkflowFiled: "Protocolado", WorkflowCompleted: "Cumprido",
	}[s]
}

// workflowTable is the state machine: the status after an action, by status.
var workflowTable = map[WorkflowStatus]map[WorkflowAction]WorkflowStatus{
	WorkflowTriage:     {ActionAssign: WorkflowAssigned},
	WorkflowAssigned:   {ActionAssign: WorkflowAssigned, ActionStart: WorkflowInProgress},
	WorkflowInProgress: {ActionAssign: WorkflowInProgress, ActionFile: WorkflowFiled},
	WorkflowFiled:      {ActionApprove: WorkflowCompleted, ActionReturn: WorkflowInProgress},
}

// After is the status after the action, or false when the action is not allowed
// from this status.
func (s WorkflowStatus) After(action WorkflowAction) (WorkflowStatus, bool) {
	next, ok := workflowTable[s][action]

	return next, ok
}

// FiledAfter reports whether filedAt is after fatal when read in timeZone
// (CPC Art. 213, parágrafo único).
func FiledAfter(filedAt time.Time, fatal date.Date, timeZone string) (bool, error) {
	loc, err := time.LoadLocation(timeZone)
	if err != nil {
		return false, err
	}

	return date.Of(filedAt.In(loc)).After(fatal), nil
}
