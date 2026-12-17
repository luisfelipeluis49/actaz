package retention

import (
	"context"

	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/vault"
)

// RevealAction is the activity-log action of a credential reveal.
const RevealAction = "court_credential.revealed"

// DomicilioAdminPrefix is the prefix of the Domicílio administrative log actions.
const DomicilioAdminPrefix = "domicilio.admin."

// Report holds the counts of one retention run. Never any content: this is all that is logged.
type Report struct {
	PublicationsScrubbed          int64 `json:"publications_scrubbed"`
	RevisionsDeleted              int64 `json:"revisions_deleted"`
	RevealLogsDeleted             int64 `json:"reveal_logs_deleted"`
	ViewsDeleted                  int64 `json:"views_deleted"`
	DomicilioCommunicationsDelete int64 `json:"domicilio_communications_deleted"`
	DomicilioOpeningsDeleted      int64 `json:"domicilio_openings_deleted"`
	DomicilioAdminLogsDeleted     int64 `json:"domicilio_admin_logs_deleted"`
	VaultDocumentsErased          int64 `json:"vault_documents_erased"`
	SignersScrubbed               int64 `json:"signers_scrubbed"`
}

// Purge applies every period on today (America/Sao_Paulo) to every firm. Idempotent.
func Purge(ctx context.Context, today date.Date) (Report, error) {
	return purgeScope(ctx, today, scope{cutoff: Cutoff(today)})
}

// PurgeCase is the same purge limited to one case, for an erasure request whose period already ended.
func PurgeCase(ctx context.Context, today date.Date, legalCase *models.LegalCase) (Report, error) {
	s := scope{cutoff: Cutoff(today), firmID: &legalCase.FirmID, caseID: &legalCase.ID}

	return purgeScope(ctx, today, s)
}

func purgeScope(ctx context.Context, today date.Date, s scope) (Report, error) {
	erased, err := purgeVault(ctx, today, s)
	if err != nil {
		return Report{}, err
	}

	report := Report{VaultDocumentsErased: erased}
	err = db.Transaction(ctx, func(ctx context.Context) error {
		if _, err := db.Exec(ctx, "SELECT set_config('actaz.erasure', 'on', true)"); err != nil {
			return err
		}

		return s.purgeRows(ctx, &report)
	})

	return report, err
}

// purgeVault erases the documents and filing proofs of the eligible cases (support/vault owns the rules).
func purgeVault(ctx context.Context, today date.Date, s scope) (int64, error) {
	cases, err := db.Select[models.LegalCase](ctx, `SELECT c.* FROM legal_cases c WHERE `+finalStatusSQL+`
		AND `+caseScopeSQL+` AND EXISTS (SELECT 1 FROM vault_documents d
			WHERE d.legal_case_id = c.id AND d.firm_id = c.firm_id AND d.erased_at IS NULL)
		ORDER BY c.firm_id, c.id`, s.cutoff, s.caseID, s.caseID, s.firmID)
	if err != nil {
		return 0, err
	}

	var total int64
	for i := range cases {
		n, err := vault.PurgeCase(ctx, today, &cases[i])
		if err != nil {
			return total, err
		}
		total += n
	}

	return total, nil
}
