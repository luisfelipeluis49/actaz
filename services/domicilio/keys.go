package domicilio

import (
	"context"

	"go.laravel.com/crypt"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/cnj"
	"github.com/luisfelipeluis49/actaz/support/sealed"
)

// KeyRotators returns the sealed.ServiceRotator entries for Domicílio's
// ModeService columns (domicilio_communications and domicilio_openings).
func KeyRotators() []sealed.ServiceRotator {
	return []sealed.ServiceRotator{
		{Name: "domicilio_communications", Run: rotateCommunications},
		{Name: "domicilio_openings", Run: rotateOpenings},
	}
}

func rotateCommunications(ctx context.Context, dryRun bool) (int64, error) {
	rows, err := model.Query[models.DomicilioCommunication]().OrderBy("id").Get(ctx)
	if err != nil {
		return 0, err
	}
	var count int64
	for i := range rows {
		changed, err := rotateOneCommunication(ctx, &rows[i], dryRun)
		if err != nil {
			return count, err
		}
		if changed {
			count++
		}
	}

	return count, nil
}

func rotateOneCommunication(ctx context.Context, comm *models.DomicilioCommunication, dryRun bool) (bool, error) {
	if !commNeedsRotation(comm) {
		return false, nil
	}
	if dryRun {
		return true, nil
	}
	process := comm.ProcessNumber()
	index, err := recomputeCNJIndex(ctx, comm.FirmID, process)
	if err != nil {
		return false, err
	}
	vals := db.Values{"source_process": crypt.NewEncrypted(process), "case_number_index": index}
	if comm.Content != nil {
		enc := crypt.NewEncrypted(comm.Content.Value)
		vals["content"] = &enc
	}

	return true, model.Update(ctx, comm, vals)
}

func recomputeCNJIndex(ctx context.Context, firmID int64, process string) (*string, error) {
	parsed, err := cnj.Parse(process)
	if err != nil {
		return nil, nil
	}
	v, err := sealed.IndexOf(ctx, sealed.LabelCNJ, firmID, parsed.String())

	return &v, err
}

func commNeedsRotation(comm *models.DomicilioCommunication) bool {
	if comm.SourceProcess.UsesPreviousKey() {
		return true
	}

	return comm.Content != nil && comm.Content.UsesPreviousKey()
}

func rotateOpenings(ctx context.Context, dryRun bool) (int64, error) {
	rows, err := model.Query[models.DomicilioOpening]().OrderBy("id").Get(ctx)
	if err != nil {
		return 0, err
	}
	if dryRun {
		return countStaleOpenings(rows), nil
	}

	return rewriteOpeningsInErasureTx(ctx, rows)
}

func countStaleOpenings(rows []models.DomicilioOpening) int64 {
	var count int64
	for i := range rows {
		if rows[i].CPF != nil && rows[i].CPF.UsesPreviousKey() {
			count++
		}
	}

	return count
}

func rewriteOpeningsInErasureTx(ctx context.Context, rows []models.DomicilioOpening) (int64, error) {
	if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
		return 0, err
	}
	var count int64
	for i := range rows {
		if rows[i].CPF == nil || !rows[i].CPF.UsesPreviousKey() {
			continue
		}
		enc := crypt.NewEncrypted(rows[i].CPF.Value)
		if _, err := db.Exec(ctx, "UPDATE domicilio_openings SET cpf = ? WHERE id = ?", enc, rows[i].ID); err != nil {
			return count, err
		}
		count++
	}

	return count, nil
}
