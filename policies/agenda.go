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

// OwnTask says the member may reach one task: it is in the current firm and
// not linked to a case the member may not see. Either failure is a 404, like a
// missing ID. It does not check `agenda.manage`; handlers authorize
// ManageAgenda before the lookup (handlers/agenda.findOwned).
func OwnTask(task *models.Task) auth.Ability[models.User] {
	return reachable(task.FirmID, task.LegalCaseID)
}

// OwnAppointment is OwnTask for an appointment.
func OwnAppointment(appointment *models.Appointment) auth.Ability[models.User] {
	return reachable(appointment.FirmID, appointment.LegalCaseID)
}

func reachable(firmID int64, caseID *int64) auth.Ability[models.User] {
	return func(ctx context.Context, _ *models.User) error {
		if !inCurrentFirm(ctx, firmID) {
			return auth.DenyAsNotFound()
		}

		return linkedCaseVisible(ctx, caseID)
	}
}

// linkedCaseVisible denies with 404 unless the member may see the linked case.
func linkedCaseVisible(ctx context.Context, caseID *int64) error {
	viewer, err := agenda.RequireViewer(ctx)
	if err != nil {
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
