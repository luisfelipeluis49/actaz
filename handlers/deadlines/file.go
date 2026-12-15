package deadlines

import (
	"fmt"
	"io"
	"strings"
	"time"

	"go.laravel.com/auth"
	"go.laravel.com/validation"
	"go.laravel.com/validation/rule"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/deadlinecalc"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

const maxProofBytes = models.ProofMaxKilobytes * 1024

// FileInput validates the filing proof upload and metadata on POST /protocolo.
type FileInput struct {
	ProtocolNumber string      `json:"protocol_number"`
	FiledAt        string      `json:"filed_at"`
	Proof          *web.Upload `json:"proof"`
}

// Authorize checks base deadline view access before validation.
func (FileInput) Authorize(r *web.Request) error {
	return auth.Authorize(r, policies.ViewDeadlines())
}

// Rules validates protocol number, timestamp, and mandatory proof attachment.
func (in *FileInput) Rules() validation.Rules {
	return validation.For(in,
		rule.Field(&in.ProtocolNumber,
			rule.Required.Message("Informe o número do protocolo."),
			rule.Max(100).Message("Use no máximo 100 caracteres."),
		),
		rule.Field(&in.FiledAt, rule.Required.Message("Informe a data e a hora do protocolo.")),
		rule.Field(&in.Proof, rule.Required.Message("Anexe o comprovante do protocolo.")),
	)
}

// File records a court filing with its mandatory encrypted Vault proof.
func File(r *web.Request) *web.Response {
	d, c, err := authorizeDeadlineAction(r, policies.WorkDeadline())
	if err != nil {
		return web.Fail(err)
	}
	in, err := r.Validate[FileInput]()
	if err != nil {
		return web.Fail(err)
	}
	filing, err := buildFilingInput(in)
	if err != nil {
		return web.Fail(err)
	}
	out, err := deadlinecalc.File(r, d.FirmID, d.ID, &c, models.CurrentUser(r).ID, filing)
	if err != nil {
		return web.Fail(err)
	}

	return filingRedirect(out)
}

func buildFilingInput(in FileInput) (deadlinecalc.NewFilingProof, error) {
	filedAt, err := parseFiledAt(in.FiledAt)
	if err != nil {
		return deadlinecalc.NewFilingProof{}, err
	}
	data, err := readProofBytes(in.Proof)
	if err != nil {
		return deadlinecalc.NewFilingProof{}, err
	}

	return deadlinecalc.NewFilingProof{
		Bytes: data, ProtocolNumber: strings.TrimSpace(in.ProtocolNumber), FiledAt: filedAt,
	}, nil
}

func parseFiledAt(raw string) (time.Time, error) {
	filedAt, ok := deadlinecalc.ParseLocalTimestamp(raw)
	if !ok {
		return time.Time{}, httperr.Field("filed_at", "Informe uma data e hora válidas.")
	}

	return filedAt, nil
}

func readProofBytes(file *web.Upload) ([]byte, error) {
	if file.Size > maxProofBytes {
		return nil, httperr.Field("proof", "O comprovante deve ter no máximo 5 MB.")
	}
	opened, err := file.Open()
	if err != nil {
		return nil, err
	}
	defer func() { _ = opened.Close() }()
	data, err := io.ReadAll(io.LimitReader(opened, maxProofBytes+1))
	if err != nil {
		return nil, err
	}
	if len(data) == 0 || len(data) > maxProofBytes {
		return nil, httperr.Field("proof", "O comprovante deve ter no máximo 5 MB.")
	}

	return data, nil
}

func filingRedirect(out deadlinecalc.FilingOutcome) *web.Response {
	redirect := web.Redirect(detailPath(out.Deadline.ID))
	if out.Late {
		return redirect.With("warning", fmt.Sprintf(
			"Protocolo registrado após o prazo fatal, no horário local do juízo (%s; Art. 213, parágrafo único, CPC). Verifique a tempestividade antes da conferência.",
			out.TimeZone,
		))
	}

	return redirect.With("status", "Protocolo registrado. Aguardando conferência por outra pessoa.")
}
