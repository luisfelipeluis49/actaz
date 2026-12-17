package casefees

import (
	"context"
	"strings"
	"unicode/utf8"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

type storedDestaque struct {
	ID                               int64  `db:"id"`
	AgreementID                      int64  `db:"agreement_id"`
	EventID                          int64  `db:"event_id"`
	Status                           string `db:"status"`
	LiftingReference                 string `db:"lifting_reference"`
	EndedMandateConfirmed            bool   `db:"ended_mandate_confirmed"`
	EndedMandate                     bool   `db:"ended_mandate"`
	IssuanceAlreadyRecorded          bool   `db:"issuance_already_recorded"`
	IssuanceAlreadyRecordedConfirmed bool   `db:"issuance_already_recorded_confirmed"`
}

// DestaqueRequests lists all destaque requests on a case.
func DestaqueRequests(ctx context.Context, firmID, caseID int64) ([]DestaqueRequest, error) {
	rows, err := db.Select[storedDestaque](ctx, `SELECT r.id, r.agreement_id, r.event_id, r.status, r.lifting_reference_encrypted AS lifting_reference,
		r.ended_mandate_confirmed,
		(lc.status IN ('closed','archived') OR COALESCE(c.contract_mandate_ended_on IS NOT NULL, false)) AS ended_mandate,
		COALESCE(e.stage IN ('a_receber','receita_realizada'), false) AS issuance_already_recorded,
		r.issuance_already_recorded_confirmed
		FROM case_fee_destaque_requests r
		JOIN legal_cases lc ON lc.firm_id = r.firm_id AND lc.id = r.legal_case_id
		LEFT JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
		LEFT JOIN case_fee_events e ON e.firm_id = r.firm_id AND e.id = r.event_id
		WHERE r.firm_id = ? AND r.legal_case_id = ? ORDER BY r.id DESC`, firmID, caseID)
	if err != nil {
		return nil, err
	}
	out := make([]DestaqueRequest, 0, len(rows))
	for _, r := range rows {
		ref, err := decryptStr(ctx, r.LiftingReference)
		if err != nil {
			return nil, err
		}
		out = append(out, mapDestaque(r, ref))
	}

	return out, nil
}

func mapDestaque(r storedDestaque, ref string) DestaqueRequest {
	return DestaqueRequest{
		ID: r.ID, AgreementID: r.AgreementID, EventID: r.EventID, Status: r.Status,
		LiftingReference: ref, EndedMandateConfirmed: r.EndedMandateConfirmed,
		EndedMandate: r.EndedMandate, IssuanceAlreadyRecorded: r.IssuanceAlreadyRecorded,
		IssuanceAlreadyRecordedConfirmed: r.IssuanceAlreadyRecordedConfirmed,
	}
}

// CreateDestaqueRequest creates a draft destaque request.
func CreateDestaqueRequest(ctx context.Context, firmID, caseID, agreementID, eventID int64, ref string, membershipID, actorID int64) (int64, error) {
	if strings.TrimSpace(ref) == "" || utf8.RuneCountInString(ref) > 120 {
		return 0, httperr.Field("lifting_reference", "Informe a referência do pedido de destaque (até 120 caracteres).")
	}
	encRef, err := encryptStr(ctx, strings.TrimSpace(ref))
	if err != nil {
		return 0, err
	}

	return db.TransactionValue(ctx, func(ctx context.Context) (int64, error) {
		return insertDestaqueTx(ctx, firmID, caseID, agreementID, eventID, encRef, membershipID, actorID)
	})
}

func insertDestaqueTx(ctx context.Context, firmID, caseID, agreementID, eventID int64, encRef string, membershipID, actorID int64) (int64, error) {
	if err := lockFirm(ctx, firmID); err != nil {
		return 0, err
	}
	if err := validateDestaqueRefs(ctx, firmID, caseID, agreementID, eventID, membershipID); err != nil {
		return 0, err
	}
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO case_fee_destaque_requests
		(firm_id, legal_case_id, agreement_id, event_id, lifting_reference_encrypted, created_by)
		VALUES (?, ?, ?, ?, ?, ?) RETURNING id`, firmID, caseID, agreementID, eventID, encRef, membershipID)
	if err != nil || len(rows) == 0 {
		return 0, err
	}
	err = auditTx(ctx, firmID, actorID, "finance.case_fee_destaque.created", "CaseFeeDestaqueRequest", rows[0].ID, map[string]any{"kind": "destaque"})

	return rows[0].ID, err
}

func validateDestaqueRefs(ctx context.Context, firmID, caseID, agreementID, eventID, membershipID int64) error {
	if err := requireMember(ctx, firmID, membershipID); err != nil {
		return err
	}
	if !hasRow(ctx, "SELECT id FROM legal_cases WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, caseID) {
		return httperr.NotFound()
	}
	if !hasRow(ctx, "SELECT id FROM case_fee_agreements WHERE firm_id = ? AND legal_case_id = ? AND id = ?", firmID, caseID, agreementID) {
		return httperr.NotFound()
	}
	if !hasRow(ctx, "SELECT id FROM case_fee_events WHERE firm_id = ? AND legal_case_id = ? AND id = ?", firmID, caseID, eventID) {
		return httperr.NotFound()
	}

	return nil
}

// ReadyDestaqueRequest transitions a draft destaque request to pronto_para_protocolo.
func ReadyDestaqueRequest(ctx context.Context, firmID, requestID int64, confirmEndedMandate bool, actorID int64) (DestaqueWarnings, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (DestaqueWarnings, error) {
		if err := lockFirm(ctx, firmID); err != nil {
			return DestaqueWarnings{}, err
		}
		if err := lockDestaqueCase(ctx, firmID, requestID); err != nil {
			return DestaqueWarnings{}, err
		}

		return execReadyDestaque(ctx, firmID, requestID, confirmEndedMandate, actorID)
	})
}

func lockDestaqueCase(ctx context.Context, firmID, requestID int64) error {
	type cRow struct {
		CaseID int64 `db:"legal_case_id"`
	}
	rows, err := db.Select[cRow](ctx, "SELECT legal_case_id FROM case_fee_destaque_requests WHERE firm_id = ? AND id = ?", firmID, requestID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
	}
	if !hasRow(ctx, "SELECT id FROM legal_cases WHERE firm_id = ? AND id = ? FOR UPDATE", firmID, rows[0].CaseID) {
		return httperr.NotFound()
	}

	return nil
}

func execReadyDestaque(ctx context.Context, firmID, requestID int64, confirmEnded bool, actorID int64) (DestaqueWarnings, error) {
	type rRow struct {
		Status   string `db:"status"`
		Ended    bool   `db:"ended"`
		HasRef   bool   `db:"has_ref"`
		HasFiled bool   `db:"has_filed"`
		Stage    string `db:"stage"`
	}
	rows, err := db.Select[rRow](ctx, `SELECT r.status,
		(lc.status IN ('closed','archived') OR COALESCE(c.contract_mandate_ended_on IS NOT NULL, false)) AS ended,
		a.contract_reference_encrypted IS NOT NULL AS has_ref, a.contract_filed_on IS NOT NULL AS has_filed,
		COALESCE(e.stage, '') AS stage
		FROM case_fee_destaque_requests r
		JOIN legal_cases lc ON lc.firm_id = r.firm_id AND lc.id = r.legal_case_id
		LEFT JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
		JOIN case_fee_agreements a ON a.firm_id = r.firm_id AND a.id = r.agreement_id
		LEFT JOIN case_fee_events e ON e.firm_id = r.firm_id AND e.id = r.event_id
		WHERE r.firm_id = ? AND r.id = ? FOR UPDATE OF r`, firmID, requestID)
	if err != nil || len(rows) == 0 {
		return DestaqueWarnings{}, notFoundOrErr(err)
	}
	r := rows[0]
	if r.Status != "rascunho" || !r.HasRef || !r.HasFiled {
		return DestaqueWarnings{}, httperr.Field("stage", "Para protocolar, o acordo precisa ter referência escrita assinada e data de juntada aos autos.")
	}
	if r.Ended && !confirmEnded {
		return DestaqueWarnings{}, httperr.Field("confirm_ended_mandate", "O mandato ou o processo está encerrado. Confirme a necessidade de medida autônoma.")
	}

	return finishReadyDestaque(ctx, firmID, requestID, r.Ended, confirmEnded, r.Stage == "a_receber" || r.Stage == "receita_realizada", actorID)
}

func finishReadyDestaque(ctx context.Context, firmID, requestID int64, ended, confirmEnded, issued bool, actorID int64) (DestaqueWarnings, error) {
	if _, err := db.Exec(ctx, "UPDATE case_fee_destaque_requests SET status = 'pronto_para_protocolo', ended_mandate_confirmed = ?, updated_at = now() WHERE firm_id = ? AND id = ?",
		ended && confirmEnded, firmID, requestID); err != nil {
		return DestaqueWarnings{}, err
	}
	err := auditTx(ctx, firmID, actorID, "finance.case_fee_destaque.readied", "CaseFeeDestaqueRequest", requestID, map[string]any{"kind": "destaque"})

	return DestaqueWarnings{EndedMandate: ended, IssuanceAlreadyRecorded: issued}, err
}

// ProtocolarDestaqueRequest transitions a ready destaque request to protocolado.
func ProtocolarDestaqueRequest(ctx context.Context, firmID, requestID int64, confirmEnded, confirmIssued bool, actorID int64) (DestaqueWarnings, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) (DestaqueWarnings, error) {
		if err := lockFirm(ctx, firmID); err != nil {
			return DestaqueWarnings{}, err
		}
		if err := lockDestaqueCase(ctx, firmID, requestID); err != nil {
			return DestaqueWarnings{}, err
		}

		return execProtocolarDestaque(ctx, firmID, requestID, confirmEnded, confirmIssued, actorID)
	})
}

func execProtocolarDestaque(ctx context.Context, firmID, requestID int64, confirmEnded, confirmIssued bool, actorID int64) (DestaqueWarnings, error) {
	type pRow struct {
		Status string `db:"status"`
		Ended  bool   `db:"ended"`
		Stage  string `db:"stage"`
	}
	rows, err := db.Select[pRow](ctx, `SELECT r.status,
		(lc.status IN ('closed','archived') OR COALESCE(c.contract_mandate_ended_on IS NOT NULL, false)) AS ended,
		COALESCE(e.stage, '') AS stage
		FROM case_fee_destaque_requests r
		JOIN legal_cases lc ON lc.firm_id = r.firm_id AND lc.id = r.legal_case_id
		LEFT JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
		LEFT JOIN case_fee_events e ON e.firm_id = r.firm_id AND e.id = r.event_id
		WHERE r.firm_id = ? AND r.id = ? FOR UPDATE OF r`, firmID, requestID)
	if err != nil || len(rows) == 0 || rows[0].Status != "pronto_para_protocolo" {
		return DestaqueWarnings{}, notFoundOrErr(err)
	}
	w := DestaqueWarnings{EndedMandate: rows[0].Ended, IssuanceAlreadyRecorded: rows[0].Stage == "a_receber" || rows[0].Stage == "receita_realizada"}
	if w.EndedMandate && !confirmEnded {
		return DestaqueWarnings{}, httperr.Field("confirm_ended_mandate", "O mandato ou o processo está encerrado. Confirme a necessidade de medida autônoma.")
	}
	if w.IssuanceAlreadyRecorded && !confirmIssued {
		return DestaqueWarnings{}, httperr.Field("confirm_issuance_already_recorded", "Há emissão registrada para este evento. Confirme que revisou a possibilidade de protocolo anterior à expedição.")
	}

	return finishProtocolarDestaque(ctx, firmID, requestID, w, confirmEnded, confirmIssued, actorID)
}

func finishProtocolarDestaque(ctx context.Context, firmID, requestID int64, w DestaqueWarnings, confirmEnded, confirmIssued bool, actorID int64) (DestaqueWarnings, error) {
	if _, err := db.Exec(ctx, `UPDATE case_fee_destaque_requests SET status = 'protocolado',
		ended_mandate_confirmed = ended_mandate_confirmed OR ?,
		issuance_already_recorded_confirmed = issuance_already_recorded_confirmed OR ?, updated_at = now()
		WHERE firm_id = ? AND id = ?`,
		w.EndedMandate && confirmEnded, w.IssuanceAlreadyRecorded && confirmIssued, firmID, requestID); err != nil {
		return DestaqueWarnings{}, err
	}
	err := auditTx(ctx, firmID, actorID, "finance.case_fee_destaque.protocolado", "CaseFeeDestaqueRequest", requestID, map[string]any{"kind": "destaque"})

	return w, err
}
