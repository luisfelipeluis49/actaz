package deadlinecalc

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"maps"
	"strings"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/sod"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/vault"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// NewFilingProof holds the validated upload and metadata for a court filing.
type NewFilingProof struct {
	Bytes          []byte
	ProtocolNumber string
	FiledAt        time.Time
}

// FilingOutcome reports the stored filing result and court time-zone check.
type FilingOutcome struct {
	Deadline models.Deadline
	Late     bool
	TimeZone string
}

// FindVisible returns the firm's deadline and its case when visible to the viewer.
func FindVisible(ctx context.Context, deadlineID int64) (models.Deadline, models.LegalCase, error) {
	viewer, err := legalcase.RequireViewer(ctx)
	if err != nil {
		return models.Deadline{}, models.LegalCase{}, auth.DenyAsNotFound()
	}
	visible, args := viewer.VisibleCaseIDs(ctx)
	d, err := model.Query[models.Deadline]().
		WhereEq("id", deadlineID).WhereEq("firm_id", viewer.FirmID).
		WhereRaw("legal_case_id IN ("+visible+")", args...).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Deadline{}, models.LegalCase{}, httperr.NotFound()
	}
	if err != nil {
		return models.Deadline{}, models.LegalCase{}, err
	}
	c, err := legalcase.FindVisible(ctx, d.LegalCaseID)

	return d, *c, err
}

// CourtTimeZone returns the court's IANA time zone for a deadline (CPC Art. 213).
func CourtTimeZone(ctx context.Context, d *models.Deadline, c *models.LegalCase) (string, error) {
	return models.TimeZoneFor(ctx, CourtFor(d.CourtRef, c))
}

// ParseLocalTimestamp parses a datetime-local string as São Paulo wall-clock time.
func ParseLocalTimestamp(raw string) (time.Time, bool) {
	t, err := time.ParseInLocation("2006-01-02T15:04", strings.TrimSpace(raw), zone.Location)
	if err != nil {
		return time.Time{}, false
	}

	return t.UTC(), true
}

// Assign assigns or reassigns a lawyer to the deadline under FOR UPDATE.
func Assign(ctx context.Context, firmID, deadlineID int64, c *models.LegalCase, actorID, assigneeID int64) (models.Deadline, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (models.Deadline, error) {
		d, from, to, err := lockTransition(ctx, firmID, deadlineID, models.ActionAssign)
		if err != nil {
			return d, err
		}
		if err := checkAssigneeEligible(ctx, d.FirmID, c.ID, assigneeID); err != nil {
			return d, err
		}
		prev := d.AssigneeID
		if err := model.Update(ctx, &d, db.Values{"assignee_id": assigneeID, "workflow_status": string(to)}); err != nil {
			return d, err
		}
		extra := map[string]any{"assignee_id": assigneeID, "previous_assignee_id": prev}

		return d, logWorkflow(ctx, &d, actorID, "deadline.assigned", from, to, extra)
	})
}

func checkAssigneeEligible(ctx context.Context, firmID, caseID, assigneeID int64) error {
	member, err := tenancy.Resolve(ctx, assigneeID, firmID)
	if err != nil {
		return err
	}
	canView, err := legalcase.CanViewID(ctx, assigneeID, firmID, &caseID)
	if err != nil {
		return err
	}
	if member == nil || !member.Can(policies.PermissionCasesManage) || !canView {
		return invalid("assignee_id", "Selecione um advogado ativo do escritório, com acesso a este processo.")
	}

	return nil
}

// Start marks an assigned deadline as in progress by its assignee under FOR UPDATE.
func Start(ctx context.Context, firmID, deadlineID, actorID int64) (models.Deadline, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (models.Deadline, error) {
		d, from, to, err := lockTransition(ctx, firmID, deadlineID, models.ActionStart)
		if err != nil {
			return d, err
		}
		if d.AssigneeID == nil || *d.AssigneeID != actorID {
			return d, invalid("workflow", "Somente o responsável pelo prazo pode iniciar o trabalho.")
		}
		if err := model.Update(ctx, &d, db.Values{"workflow_status": string(to)}); err != nil {
			return d, err
		}

		return d, logWorkflow(ctx, &d, actorID, "deadline.started", from, to, nil)
	})
}

// File records a court filing with its mandatory Vault proof under FOR UPDATE.
func File(ctx context.Context, firmID, deadlineID int64, c *models.LegalCase, actorID int64, in NewFilingProof) (FilingOutcome, error) {
	if in.FiledAt.After(date.Now(ctx).Add(time.Minute)) {
		return FilingOutcome{}, invalid("filed_at", "A data e hora do protocolo não podem estar no futuro.")
	}
	prep, mimeType, err := vault.PrepareFilingProof(ctx, firmID, in.Bytes)
	if err != nil {
		return FilingOutcome{}, err
	}
	out, err := commitFiling(ctx, firmID, deadlineID, c, actorID, prep, mimeType, in)
	if err != nil {
		_ = vault.DiscardObject(ctx, prep.StoragePath)
	}

	return out, err
}

func commitFiling(ctx context.Context, firmID, deadlineID int64, c *models.LegalCase, actorID int64, prep vault.PreparedDocument, mimeType string, in NewFilingProof) (FilingOutcome, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (FilingOutcome, error) {
		d, from, to, err := lockTransition(ctx, firmID, deadlineID, models.ActionFile)
		if err != nil {
			return FilingOutcome{}, err
		}

		return persistFilingInTx(ctx, d, c, actorID, prep, mimeType, in, from, to)
	})
}

func persistFilingInTx(ctx context.Context, d models.Deadline, c *models.LegalCase, actorID int64, prep vault.PreparedDocument, mimeType string, in NewFilingProof, from, to models.WorkflowStatus) (FilingOutcome, error) {
	tz, late, err := checkFilingTiming(ctx, &d, c, in.FiledAt)
	if err != nil {
		return FilingOutcome{}, err
	}
	proofID, err := vault.StoreFilingProofInTx(ctx, d, *c, actorID, prep, in.ProtocolNumber, mimeType, in.FiledAt)
	if err != nil {
		return FilingOutcome{}, err
	}
	if err := model.Update(ctx, &d, db.Values{"workflow_status": string(to)}); err != nil {
		return FilingOutcome{}, err
	}
	extra := map[string]any{"filing_proof_id": proofID, "after_fatal_deadline": late, "time_zone": tz}

	return FilingOutcome{Deadline: d, Late: late, TimeZone: tz}, logWorkflow(ctx, &d, actorID, "deadline.filed", from, to, extra)
}

func checkFilingTiming(ctx context.Context, d *models.Deadline, c *models.LegalCase, filedAt time.Time) (string, bool, error) {
	tz, err := CourtTimeZone(ctx, d, c)
	if err != nil {
		return "", false, err
	}
	late, err := models.FiledAfter(filedAt, d.FatalDeadline, tz)

	return tz, late, err
}

// Approve double-checks a filed deadline and marks it completed under FOR UPDATE.
func Approve(ctx context.Context, firmID, deadlineID, actorID int64) (models.Deadline, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (models.Deadline, error) {
		d, from, to, err := lockTransition(ctx, firmID, deadlineID, models.ActionApprove)
		if err != nil {
			return d, err
		}
		proof, err := reviewProof(ctx, &d, actorID, models.ReviewApproved, nil)
		if err != nil {
			return d, err
		}
		extra := map[string]any{"filing_proof_id": proof.ID, "filed_by_id": proof.UploadedByID}
		if err := logWorkflow(ctx, &d, actorID, "deadline.double_checked", from, to, extra); err != nil {
			return d, err
		}

		return d, MarkCompleted(ctx, &d, actorID)
	})
}

// ReturnToWork returns a filed deadline to in_progress with a reason under FOR UPDATE.
func ReturnToWork(ctx context.Context, firmID, deadlineID, actorID int64, reason string) (models.Deadline, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (models.Deadline, error) {
		d, from, to, err := lockTransition(ctx, firmID, deadlineID, models.ActionReturn)
		if err != nil {
			return d, err
		}
		proof, err := reviewProof(ctx, &d, actorID, models.ReviewReturned, &reason)
		if err != nil {
			return d, err
		}
		if err := model.Update(ctx, &d, db.Values{"workflow_status": string(to)}); err != nil {
			return d, err
		}

		return d, logWorkflow(ctx, &d, actorID, "deadline.returned", from, to, map[string]any{"filing_proof_id": proof.ID})
	})
}

func reviewProof(ctx context.Context, d *models.Deadline, actorID int64, status string, reason *string) (*models.FilingProof, error) {
	proof, err := reviewableProof(ctx, d, actorID)
	if err != nil {
		return nil, err
	}

	return proof, vault.RecordProofReview(ctx, proof, status, actorID, reason)
}

func reviewableProof(ctx context.Context, d *models.Deadline, actorID int64) (*models.FilingProof, error) {
	proof, err := vault.LatestProofFor(ctx, d.FirmID, d.ID)
	if err != nil {
		return nil, err
	}
	if proof == nil {
		return nil, invalid("workflow", "Este prazo não tem comprovante de protocolo.")
	}
	if err := sod.Enforce(ctx, d.FirmID, actorID, proof.UploadedByID, sod.DeadlineDoubleCheck, "Deadline", d.ID); err != nil {
		if errors.Is(err, sod.ErrRefused) {
			return nil, invalid("workflow", err.Error())
		}

		return nil, err
	}

	return proof, nil
}

func lockTransition(ctx context.Context, firmID, deadlineID int64, action models.WorkflowAction) (models.Deadline, models.WorkflowStatus, models.WorkflowStatus, error) {
	d, err := model.Query[models.Deadline]().WhereEq("firm_id", firmID).WhereEq("id", deadlineID).LockForUpdate().First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return d, "", "", httperr.NotFound()
	}
	if err != nil {
		return d, "", "", err
	}
	from, to, err := transition(&d, action)

	return d, from, to, err
}

func transition(d *models.Deadline, action models.WorkflowAction) (models.WorkflowStatus, models.WorkflowStatus, error) {
	if d.CancelledAt != nil {
		return "", "", invalid("workflow", "Este prazo foi cancelado e não admite mais andamento.")
	}
	from := d.Workflow()
	to, ok := from.After(action)
	if !ok {
		return "", "", invalid("workflow", fmt.Sprintf("Não é possível %s um prazo com situação %q.", actionVerb(action), from.Label()))
	}

	return from, to, nil
}

func actionVerb(action models.WorkflowAction) string {
	return map[models.WorkflowAction]string{
		models.ActionAssign: "atribuir", models.ActionStart: "iniciar",
		models.ActionFile: "protocolar", models.ActionApprove: "conferir", models.ActionReturn: "devolver",
	}[action]
}

func logWorkflow(ctx context.Context, d *models.Deadline, actorID int64, action string, from, to models.WorkflowStatus, extra map[string]any) error {
	meta := map[string]any{"legal_case_id": d.LegalCaseID, "from": string(from), "to": string(to)}
	maps.Copy(meta, extra)

	return logDeadline(ctx, d, &actorID, action, meta)
}
