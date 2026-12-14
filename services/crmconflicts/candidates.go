package crmconflicts

import (
	"context"
	"encoding/json"

	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

type sourceKind int

const (
	srcCaseClient sourceKind = iota
	srcCaseOpponent
	srcContact
	srcLeadOpponent
	srcFormerLead
	srcFormerLeadOpponent
	srcFormerClient
	srcFormerClientOpponent
)

var allSources = []sourceKind{
	srcCaseClient, srcCaseOpponent, srcContact, srcLeadOpponent,
	srcFormerLead, srcFormerLeadOpponent, srcFormerClient, srcFormerClientOpponent,
}

func (s sourceKind) isCase() bool { return s == srcCaseOpponent || s == srcCaseClient }

func (s sourceKind) isOpponent() bool {
	return s == srcLeadOpponent || s == srcFormerLeadOpponent || s == srcFormerClientOpponent
}

func (s sourceKind) isRecord() bool {
	return s == srcFormerLead || s == srcFormerLeadOpponent || s == srcFormerClient || s == srcFormerClientOpponent
}

func (s sourceKind) label(isClient bool) string {
	switch s {
	case srcContact:
		if isClient {
			return "client"
		}

		return "lead"
	case srcLeadOpponent:
		return "lead_opponent"
	case srcCaseOpponent:
		return "case_opponent"
	case srcCaseClient:
		return "case_client"
	case srcFormerLead, srcFormerLeadOpponent:
		return "former_lead_record"
	default:
		return "former_client_record"
	}
}

type candidateRow struct {
	ID            int64   `db:"id"`
	ContactID     *int64  `db:"contact_id"`
	Name          *string `db:"name"`
	NameKey       *string `db:"name_key"`
	DocumentIndex *string `db:"document_index"`
	Sealed        bool    `db:"sealed"`
	FormerName    *string `db:"former_name"`
	IsClient      bool    `db:"is_client"`
	SealedText    *string `db:"sealed_text"`
}

var sourceSQL = map[sourceKind]string{
	srcFormerLead: `SELECT id, NULL::bigint AS contact_id, NULL::text AS name, NULL::text AS name_key,
		subject_document_index AS document_index, false AS sealed, NULL::text AS sealed_text,
		false AS is_client, subject_name AS former_name
		FROM crm_conflict_records WHERE firm_id = ? AND kind = 'ex_lead' AND id > ? ORDER BY id LIMIT ?`,
	srcFormerLeadOpponent: `SELECT r.id, NULL::bigint AS contact_id, NULL::text AS name, p.value->>'name_key' AS name_key,
		p.value->>'document_index' AS document_index, false AS sealed, NULL::text AS sealed_text,
		false AS is_client, NULL::text AS former_name
		FROM (SELECT id, opposing_parties FROM crm_conflict_records
			WHERE firm_id = ? AND kind = 'ex_lead' AND id > ? AND jsonb_array_length(opposing_parties) > 0
			ORDER BY id LIMIT ?) r
		CROSS JOIN LATERAL jsonb_array_elements(r.opposing_parties) p ORDER BY r.id`,
	srcFormerClient: `SELECT id, NULL::bigint AS contact_id, NULL::text AS name, NULL::text AS name_key,
		subject_document_index AS document_index, false AS sealed, NULL::text AS sealed_text,
		false AS is_client, subject_name AS former_name
		FROM crm_conflict_records WHERE firm_id = ? AND kind = 'ex_cliente' AND id > ? ORDER BY id LIMIT ?`,
	srcFormerClientOpponent: `SELECT r.id, NULL::bigint AS contact_id, NULL::text AS name, p.value->>'name_key' AS name_key,
		p.value->>'document_index' AS document_index, false AS sealed, NULL::text AS sealed_text,
		false AS is_client, NULL::text AS former_name
		FROM (SELECT id, opposing_parties FROM crm_conflict_records
			WHERE firm_id = ? AND kind = 'ex_cliente' AND id > ? AND jsonb_array_length(opposing_parties) > 0
			ORDER BY id LIMIT ?) r
		CROSS JOIN LATERAL jsonb_array_elements(r.opposing_parties) p ORDER BY r.id`,
	srcContact: `SELECT c.id, c.id AS contact_id, c.name, NULL::text AS name_key, NULL::text AS document_index,
		false AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, c.contact_type = 'client' AS is_client
		FROM contacts c WHERE c.firm_id = ? AND c.id > ? AND c.id <> ? AND c.anonymized_at IS NULL AND (
			c.contact_type = 'client' OR (c.contact_type = 'lead' AND EXISTS (
				SELECT 1 FROM opportunities o JOIN opportunity_opposing_parties p
				ON p.firm_id = o.firm_id AND p.opportunity_id = o.id
				WHERE o.firm_id = c.firm_id AND o.contact_id = c.id)))
		ORDER BY c.id LIMIT ?`,
	srcLeadOpponent: `SELECT p.id, NULL::bigint AS contact_id, p.name, p.name_key, p.document_index,
		false AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, false AS is_client
		FROM opportunity_opposing_parties p
		JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
		WHERE p.firm_id = ? AND p.id > ? AND o.contact_id <> ? ORDER BY p.id LIMIT ?`,
	srcCaseOpponent: `SELECT id, NULL::bigint AS contact_id, opposing_party AS name, NULL::text AS name_key,
		NULL::text AS document_index, is_sealed AS sealed, sealed_text, NULL::text AS former_name, false AS is_client
		FROM legal_cases WHERE firm_id = ? AND id > ? AND (opposing_party IS NOT NULL OR is_sealed)
		ORDER BY id LIMIT ?`,
	srcCaseClient: `SELECT lc.id, lc.contact_id, c.name, NULL::text AS name_key, NULL::text AS document_index,
		lc.is_sealed AS sealed, NULL::text AS sealed_text, NULL::text AS former_name, false AS is_client
		FROM legal_cases lc JOIN contacts c ON c.firm_id = lc.firm_id AND c.id = lc.contact_id
		WHERE lc.firm_id = ? AND lc.id > ? AND c.id <> ? AND c.anonymized_at IS NULL
		ORDER BY lc.id LIMIT ?`,
}

func candidatePage(ctx context.Context, src sourceKind, firmID, contactID, cursor, limit int64) ([]candidateRow, error) {
	query := sourceSQL[src]
	switch src {
	case srcContact, srcLeadOpponent, srcCaseClient:
		return db.Select[candidateRow](ctx, query, firmID, cursor, contactID, limit)
	default:
		return db.Select[candidateRow](ctx, query, firmID, cursor, limit)
	}
}

func candidateName(enc *crypt.Encrypter, src sourceKind, row candidateRow) string {
	if (src == srcFormerLead || src == srcFormerClient) && row.FormerName != nil {
		var dec crypt.Encrypted[string]
		if dec.Decrypt(enc, *row.FormerName) == nil {
			return dec.Value
		}

		return ""
	}
	if src == srcCaseOpponent && row.Sealed && row.SealedText != nil {
		return sealedOpposingParty(enc, *row.SealedText)
	}
	if row.Name != nil {
		return *row.Name
	}

	return ""
}

func sealedOpposingParty(enc *crypt.Encrypter, payload string) string {
	var dec crypt.Encrypted[string]
	if dec.Decrypt(enc, payload) != nil {
		return ""
	}
	var text models.CaseText
	if json.Unmarshal([]byte(dec.Value), &text) == nil && text.OpposingParty != nil {
		return *text.OpposingParty
	}

	return ""
}
