package casefees

import (
	"context"
	"strconv"
	"strings"
	"unicode/utf8"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type storedAgreement struct {
	ID                    int64   `db:"id"`
	LegalCaseID           int64   `db:"legal_case_id"`
	ClientContactID       *int64  `db:"client_contact_id"`
	Version               int32   `db:"version"`
	FeeKind               string  `db:"fee_kind"`
	AmountCents           *int64  `db:"amount_cents"`
	SuccessBps            *int32  `db:"success_bps"`
	MinimumCents          *int64  `db:"minimum_cents"`
	ContractReference     *string `db:"contract_reference"`
	ContractReferenceDate *string `db:"contract_reference_date"`
	ContractFiledOn       *string `db:"contract_filed_on"`
	RetentionClause       *string `db:"retention_clause"`
	EffectiveOn           string  `db:"effective_on"`
	SupersedesID          *int64  `db:"supersedes_id"`
}

const selectAgreementCols = `id, legal_case_id, client_contact_id, version, fee_kind, amount_cents, success_bps, minimum_cents,
	contract_reference_encrypted AS contract_reference, contract_reference_date::text AS contract_reference_date,
	contract_filed_on::text AS contract_filed_on, retention_clause_encrypted AS retention_clause,
	effective_on::text AS effective_on, supersedes_id`

// Agreements lists all fee agreement versions for a case, newest first.
func Agreements(ctx context.Context, firmID, caseID int64) ([]FeeAgreement, error) {
	rows, err := db.Select[storedAgreement](ctx, "SELECT "+selectAgreementCols+" FROM case_fee_agreements WHERE firm_id = ? AND legal_case_id = ? ORDER BY version DESC, id DESC", firmID, caseID)
	if err != nil {
		return nil, err
	}
	out := make([]FeeAgreement, 0, len(rows))
	for _, r := range rows {
		item, err := mapAgreementRow(ctx, r)
		if err != nil {
			return nil, err
		}
		out = append(out, item)
	}

	return out, nil
}

// Agreement loads a single fee agreement by ID.
func Agreement(ctx context.Context, firmID, agreementID int64) (FeeAgreement, error) {
	rows, err := db.Select[storedAgreement](ctx, "SELECT "+selectAgreementCols+" FROM case_fee_agreements WHERE firm_id = ? AND id = ?", firmID, agreementID)
	if err != nil || len(rows) == 0 {
		return FeeAgreement{}, notFoundOrErr(err)
	}

	return mapAgreementRow(ctx, rows[0])
}

// RetentionClause returns the decrypted retention clause for an agreement, if present.
func RetentionClause(ctx context.Context, firmID, agreementID int64) (*string, error) {
	type rRow struct {
		Val *string `db:"retention_clause_encrypted"`
	}
	rows, err := db.Select[rRow](ctx, "SELECT retention_clause_encrypted FROM case_fee_agreements WHERE firm_id = ? AND id = ?", firmID, agreementID)
	if err != nil || len(rows) == 0 {
		return nil, notFoundOrErr(err)
	}

	return decryptOptional(ctx, rows[0].Val)
}

func mapAgreementRow(ctx context.Context, r storedAgreement) (FeeAgreement, error) {
	ref, err := decryptOptional(ctx, r.ContractReference)
	if err != nil {
		return FeeAgreement{}, err
	}

	return FeeAgreement{
		ID: r.ID, LegalCaseID: r.LegalCaseID, ClientContactID: r.ClientContactID,
		Version: r.Version, FeeKind: r.FeeKind,
		AmountCents: optInt64Str(r.AmountCents), SuccessBps: r.SuccessBps,
		MinimumCents: optInt64Str(r.MinimumCents), ContractReference: ref,
		ContractReferenceDate: r.ContractReferenceDate, ContractFiledOn: r.ContractFiledOn,
		HasRetentionClause: r.RetentionClause != nil, EffectiveOn: r.EffectiveOn, SupersedesID: r.SupersedesID,
	}, nil
}

func optInt64Str(v *int64) *string {
	if v == nil {
		return nil
	}
	s := strconv.FormatInt(*v, 10)

	return &s
}

// CreateAgreement creates a new append-only versioned fee agreement.
func CreateAgreement(ctx context.Context, firmID int64, input NewAgreement) (int64, error) {
	if err := validateAgreement(input); err != nil {
		return 0, err
	}
	contract, err := encryptOptional(ctx, input.ContractReference)
	if err != nil {
		return 0, err
	}
	retention, err := encryptOptional(ctx, input.RetentionClause)
	if err != nil {
		return 0, err
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return insertAgreementTx(ctx, firmID, input, contract, retention)
	})
}

func insertAgreementTx(ctx context.Context, firmID int64, input NewAgreement, contract, retention *string) (int64, error) {
	if err := lockFirm(ctx, firmID); err != nil {
		return 0, err
	}
	caseContact, err := validateAgreementRefs(ctx, firmID, input)
	if err != nil {
		return 0, err
	}
	prevID, version, err := nextAgreementVersion(ctx, firmID, input.CaseID)
	if err != nil {
		return 0, err
	}
	clientID := input.ClientContactID
	if clientID == nil {
		clientID = caseContact
	}
	id, err := execInsertAgreement(ctx, firmID, input, clientID, version, prevID, contract, retention)
	if err != nil {
		return 0, err
	}
	err = auditTx(ctx, firmID, input.ActorID, "finance.case_fee_agreement.created", "CaseFeeAgreement", id, map[string]any{"kind": input.FeeKind, "version": version})

	return id, err
}

func validateAgreementRefs(ctx context.Context, firmID int64, input NewAgreement) (*int64, error) {
	type cRow struct {
		ContactID *int64 `db:"contact_id"`
	}
	rows, err := db.Select[cRow](ctx, "SELECT contact_id FROM legal_cases WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, input.CaseID)
	if err != nil || len(rows) == 0 {
		return nil, notFoundOrErr(err)
	}
	if input.ClientContactID != nil {
		if rows[0].ContactID == nil || *input.ClientContactID != *rows[0].ContactID {
			return nil, httperr.NotFound()
		}
		if err := requireContact(ctx, firmID, *input.ClientContactID, "client"); err != nil {
			return nil, err
		}
	}

	return rows[0].ContactID, validateAgreementExtras(ctx, firmID, input)
}

func validateAgreementExtras(ctx context.Context, firmID int64, input NewAgreement) error {
	if input.HourlyConfigID != nil && !hasRow(ctx, "SELECT id FROM case_billing_configs WHERE firm_id = ? AND legal_case_id = ? AND id = ?", firmID, input.CaseID, *input.HourlyConfigID) {
		return httperr.NotFound()
	}

	return requireMember(ctx, firmID, input.MembershipID)
}

func nextAgreementVersion(ctx context.Context, firmID, caseID int64) (*int64, int32, error) {
	type vRow struct {
		ID      int64 `db:"id"`
		Version int32 `db:"version"`
	}
	rows, err := db.Select[vRow](ctx, "SELECT id, version FROM case_fee_agreements WHERE firm_id = ? AND legal_case_id = ? ORDER BY version DESC, id DESC LIMIT 1 FOR UPDATE", firmID, caseID)
	if err != nil {
		return nil, 0, err
	}
	if len(rows) == 0 {
		return nil, 1, nil
	}

	return &rows[0].ID, rows[0].Version + 1, nil
}

func execInsertAgreement(ctx context.Context, firmID int64, input NewAgreement, clientID *int64, version int32, prevID *int64, contract, retention *string) (int64, error) {
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO case_fee_agreements
		(firm_id, legal_case_id, client_contact_id, version, supersedes_id, fee_kind, amount_cents, success_bps, minimum_cents,
		 hourly_config_id, contract_reference_encrypted, contract_reference_date, contract_filed_on, retention_clause_encrypted, effective_on, created_by)
		VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?::date, ?::date, ?, ?::date, ?) RETURNING id`,
		firmID, input.CaseID, clientID, version, prevID, input.FeeKind, input.AmountCents, input.SuccessBps, input.MinimumCents,
		input.HourlyConfigID, contract, input.ContractReferenceDate, input.ContractFiledOn, retention, input.EffectiveOn, input.MembershipID)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return rows[0].ID, nil
}

func validateAgreement(input NewAgreement) error {
	if !validAgreementKind(input) || !validAgreementText(input) {
		return httperr.Field("fee_kind", "Revise o tipo, o valor e as referências do contrato.")
	}
	if !validDate(input.EffectiveOn) || (input.ContractReferenceDate != nil && !validDate(*input.ContractReferenceDate)) || (input.ContractFiledOn != nil && !validDate(*input.ContractFiledOn)) {
		return httperr.Field("effective_on", "Informe datas válidas para o acordo de honorários.")
	}

	return nil
}

func validAgreementKind(input NewAgreement) bool {
	switch input.FeeKind {
	case "contratual_fixo", "contratual_mensal":
		return input.AmountCents != nil && *input.AmountCents > 0 && input.SuccessBps == nil && input.MinimumCents == nil
	case "exito":
		return input.SuccessBps != nil && *input.SuccessBps >= 1 && *input.SuccessBps <= 10000 && input.AmountCents == nil && (input.MinimumCents == nil || *input.MinimumCents > 0)
	case "hora":
		return input.HourlyConfigID != nil && input.AmountCents == nil && input.SuccessBps == nil && input.MinimumCents == nil
	default:
		return false
	}
}

func validAgreementText(input NewAgreement) bool {
	if input.ContractReference != nil && (strings.TrimSpace(*input.ContractReference) == "" || utf8.RuneCountInString(*input.ContractReference) > 120) {
		return false
	}
	if input.RetentionClause != nil && utf8.RuneCountInString(*input.RetentionClause) > 500 {
		return false
	}

	return (input.ContractReference != nil) == (input.ContractReferenceDate != nil)
}
