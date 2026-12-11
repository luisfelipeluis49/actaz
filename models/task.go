package models

import (
	"time"

	"go.laravel.com/date"
)

// Area is a part of the firm that shares the Agenda & Tasks board
// (docs/domain/agenda.md).
type Area string

// The areas of the shared board.
const (
	AreaCRM Area = "crm"
	AreaLaw Area = "law"
	AreaADM Area = "adm"
)

// TaskStatus is a Kanban column, listed in board order below.
type TaskStatus string

// The Kanban columns.
const (
	TaskTodo       TaskStatus = "todo"
	TaskInProgress TaskStatus = "in_progress"
	TaskDone       TaskStatus = "done"
)

// TaskPriority is how urgent a task is.
type TaskPriority string

// The priorities a task may have.
const (
	TaskPriorityLow    TaskPriority = "low"
	TaskPriorityNormal TaskPriority = "normal"
	TaskPriorityHigh   TaskPriority = "high"
)

// Task is a work item shared across the CRM, Jurídico and ADM areas. Priority
// has a database default, so a create may leave it empty. Timestamps are UTC.
type Task struct {
	ID                int64        `json:"id"`
	FirmID            int64        `json:"firm_id"`
	LegalCaseID       *int64       `json:"legal_case_id"`
	CollectionTitleID *int64       `json:"collection_title_id"`
	AssigneeID        *int64       `json:"assignee_id"`
	Area              Area         `json:"area"`
	Title             string       `json:"title"`
	Description       *string      `json:"description"`
	Status            TaskStatus   `json:"status"`
	DueOn             *date.Date   `json:"due_on"`
	Priority          TaskPriority `json:"priority" db:",default"`
	CompletedAt       *time.Time   `json:"completed_at"`
	CreatedByID       *int64       `json:"created_by_id"`
	CreatedAt         time.Time    `json:"created_at"`
	UpdatedAt         time.Time    `json:"updated_at"`
}

// TableName is the plural table's real name.
func (Task) TableName() string { return "tasks" }
