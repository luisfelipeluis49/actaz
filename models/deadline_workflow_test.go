package models_test

import (
	"testing"

	"github.com/luisfelipeluis49/actaz/models"
)

var (
	allStatuses = []models.WorkflowStatus{models.WorkflowTriage, models.WorkflowAssigned, models.WorkflowInProgress, models.WorkflowFiled, models.WorkflowCompleted}
	allActions  = []models.WorkflowAction{models.ActionAssign, models.ActionStart, models.ActionFile, models.ActionApprove, models.ActionReturn}
)

type step struct {
	from   models.WorkflowStatus
	action models.WorkflowAction
	to     models.WorkflowStatus
}

var allowedSteps = []step{
	{models.WorkflowTriage, models.ActionAssign, models.WorkflowAssigned},
	{models.WorkflowAssigned, models.ActionAssign, models.WorkflowAssigned},
	{models.WorkflowInProgress, models.ActionAssign, models.WorkflowInProgress},
	{models.WorkflowAssigned, models.ActionStart, models.WorkflowInProgress},
	{models.WorkflowInProgress, models.ActionFile, models.WorkflowFiled},
	{models.WorkflowFiled, models.ActionApprove, models.WorkflowCompleted},
	{models.WorkflowFiled, models.ActionReturn, models.WorkflowInProgress},
}

func TestEveryStatusAndActionPairFollowsTheTable(t *testing.T) {
	t.Parallel()

	for _, status := range allStatuses {
		for _, action := range allActions {
			got, ok := status.After(action)
			want, listed := lookup(allowedSteps, status, action)
			if ok != listed || got != want {
				t.Errorf("%s + %s = %q (%v), want %q (%v)", status, action, got, ok, want, listed)
			}
		}
	}
}

func lookup(table []step, from models.WorkflowStatus, action models.WorkflowAction) (models.WorkflowStatus, bool) {
	for _, row := range table {
		if row.from == from && row.action == action {
			return row.to, true
		}
	}

	return "", false
}

func TestCompletedIsTerminalAndFiledCannotBeReassigned(t *testing.T) {
	t.Parallel()

	for _, action := range allActions {
		if _, ok := models.WorkflowCompleted.After(action); ok {
			t.Errorf("completed accepts %s", action)
		}
	}
	if _, ok := models.WorkflowFiled.After(models.ActionAssign); ok {
		t.Error("a filed deadline can be reassigned")
	}
}

func TestNewDeadlinesStartInTriageWithoutAnAssignee(t *testing.T) {
	t.Parallel()

	seven := int64(7)
	if models.InitialWorkflow(nil) != models.WorkflowTriage || models.InitialWorkflow(&seven) != models.WorkflowAssigned {
		t.Fatal("the initial status does not follow the assignee")
	}
}
