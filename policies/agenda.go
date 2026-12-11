package policies

import (
	"context"

	"go.laravel.com/auth"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/agenda"
)

// Permission keys of the shared agenda.
const (
	PermissionAgendaView   = "agenda.view"
	PermissionAgendaManage = "agenda.manage"
)

// ViewAgenda opens the board; a member without the key gets 403.
func ViewAgenda() auth.Ability[models.User] { return holds(PermissionAgendaView) }

// ManageAgenda creates tasks and appointments; a member without the key gets 403.
func ManageAgenda() auth.Ability[models.User] { return holds(PermissionAgendaManage) }

// ManageTask changes or deletes one task. A task of another firm, or linked to
// a case the member may not see, answers 404 like a missing ID.
func ManageTask(task *models.Task) auth.Ability[models.User] {
	return manageLinked(task.FirmID, task.LegalCaseID)
}

// ManageAppointment is ManageTask for an appointment.
func ManageAppointment(appointment *models.Appointment) auth.Ability[models.User] {
	return manageLinked(appointment.FirmID, appointment.LegalCaseID)
}

func manageLinked(firmID int64, caseID *int64) auth.Ability[models.User] {
	manage := ManageAgenda()

	return func(ctx context.Context, user *models.User) error {
		if !inCurrentFirm(ctx, firmID) {
			return auth.DenyAsNotFound()
		}
		if err := linkedCaseVisible(ctx, caseID); err != nil {
			return err
		}

		return manage(ctx, user)
	}
}

// linkedCaseVisible denies with 404 unless the member may see the linked case.
func linkedCaseVisible(ctx context.Context, caseID *int64) error {
	viewer, ok := agenda.ViewerOf(ctx)
	if !ok {
		return auth.DenyAsNotFound()
	}
	visible, err := viewer.CanViewLinked(ctx, caseID)
	if err != nil {
		return err
	}
	if !visible {
		return auth.DenyAsNotFound()
	}

	return nil
}
