package models

import (
	"time"

	"go.laravel.com/date"
)

// Areas that share the Agenda & Tasks board (docs/domain/agenda.md).
var AgendaAreas = []string{"crm", "law", "adm"}

// Kanban columns in board order and the priorities a task may have.
const (
	TaskTodo       = "todo"
	TaskInProgress = "in_progress"
	TaskDone       = "done"

	TaskPriorityLow    = "low"
	TaskPriorityNormal = "normal"
	TaskPriorityHigh   = "high"
)

// TaskStatuses lists the Kanban columns in board order.
var TaskStatuses = []string{TaskTodo, TaskInProgress, TaskDone}

// TaskPriorities lists the priorities a task may have.
var TaskPriorities = []string{TaskPriorityLow, TaskPriorityNormal, TaskPriorityHigh}

// Task is a work item shared across the CRM, Jurídico and ADM areas. Priority
// has a database default, so a create may leave it empty. Timestamps are UTC.
type Task struct {
	ID                int64      `json:"id"`
	FirmID            int64      `json:"firm_id"`
	LegalCaseID       *int64     `json:"legal_case_id"`
	CollectionTitleID *int64     `json:"collection_title_id"`
	AssigneeID        *int64     `json:"assignee_id"`
	Area              string     `json:"area"`
	Title             string     `json:"title"`
	Description       *string    `json:"description"`
	Status            string     `json:"status"`
	DueOn             *date.Date `json:"due_on"`
	Priority          string     `json:"priority" db:",default"`
	CompletedAt       *time.Time `json:"completed_at"`
	CreatedByID       *int64     `json:"created_by_id"`
	CreatedAt         time.Time  `json:"created_at"`
	UpdatedAt         time.Time  `json:"updated_at"`
}

// TableName is the plural table's real name.
func (Task) TableName() string { return "tasks" }
