package deadlines

import (
	"bytes"

	"go.laravel.com/auth"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// ShowProof downloads a filing proof privately through its visible deadline.
func ShowProof(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.ViewFilingProof()); err != nil {
		return web.Fail(err)
	}
	proof, data, err := loadProofAttachment(r)
	if err != nil {
		return web.Fail(err)
	}

	return web.Attachment(proof.DownloadName(), bytes.NewReader(data)).
		WithHeader("Content-Type", proof.Mime).
		WithHeader("X-Content-Type-Options", "nosniff").
		WithHeader("Cache-Control", "private, no-store")
}

func loadProofAttachment(r *web.Request) (models.FilingProof, []byte, error) {
	deadlineID, proofID, err := proofPathIDs(r)
	if err != nil {
		return models.FilingProof{}, nil, err
	}
	d, c, err := deadlinecalc.FindVisible(r, deadlineID)
	if err != nil {
		return models.FilingProof{}, nil, err
	}

	return readAndAuditProof(r, &d, &c, proofID)
}

func proofPathIDs(r *web.Request) (int64, int64, error) {
	deadlineID, err := r.PathInt("id")
	if err != nil {
		return 0, 0, httperr.NotFound()
	}
	proofID, err := r.PathInt("proof_id")
	if err != nil {
		return 0, 0, httperr.NotFound()
	}

	return deadlineID, proofID, nil
}

func readAndAuditProof(r *web.Request, d *models.Deadline, c *models.LegalCase, proofID int64) (models.FilingProof, []byte, error) {
	proof, err := vault.FindProofForDeadline(r, d.FirmID, d.ID, proofID)
	if err != nil {
		return models.FilingProof{}, nil, err
	}
	data, err := vault.ProofContents(r, &proof)
	if err != nil {
		return models.FilingProof{}, nil, err
	}
	userID := models.CurrentUser(r).ID
	if err := legalcase.RecordView(r, c, userID, legalcase.SurfaceFilingProof); err != nil {
		return models.FilingProof{}, nil, err
	}

	return proof, data, recordProofDownload(r, &proof, userID)
}

func recordProofDownload(r *web.Request, proof *models.FilingProof, userID int64) error {
	doc, err := vault.ByFilingProof(r, proof.FirmID, proof.ID)
	if err != nil || doc == nil {
		return err
	}

	return vault.RecordAccess(r, doc.FirmID, doc.ID, userID, "download")
}
