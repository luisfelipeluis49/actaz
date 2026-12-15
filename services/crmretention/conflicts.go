package crmretention

import (
	"context"
	"encoding/json"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/services/crmconflicts"
)

type partyRow struct {
	Name     string  `db:"name"`
	NameKey  string  `db:"name_key"`
	Document *string `db:"document"`
}

type leadSubjectRow struct {
	Name       string    `db:"name"`
	TriageDate date.Date `db:"triage_date"`
	Document   *string   `db:"document"`
}

type clientSubjectRow struct {
	Name       string    `db:"name"`
	TriageDate date.Date `db:"triage_date"`
	Document   *string   `db:"document"`
	StartYear  int       `db:"start_year"`
	EndYear    int       `db:"end_year"`
}

type conflictRecordInput struct {
	firmID          int64
	name            string
	document        *string
	triageDate      date.Date
	erasedOn        date.Date
	purgeOn         *date.Date
	kind            string
	parties         []partyRow
	engagementStart *int
	engagementEnd   *int
}

func keepLeadConflict(ctx context.Context, firmID, contactID int64, today date.Date) (bool, error) {
	parties, keep, err := leadConflictParties(ctx, firmID, contactID)
	if err != nil || !keep {
		return false, err
	}
	subj, err := db.SelectOne[leadSubjectRow](ctx, leadSubjectSQL, today, firmID, contactID)
	if err != nil {
		return false, err
	}
	purge := AddYearsCC132(today, 5)

	return true, saveConflictRecord(ctx, conflictRecordInput{
		firmID: firmID, name: subj.Name, document: subj.Document, triageDate: subj.TriageDate,
		erasedOn: today, purgeOn: &purge, kind: "ex_lead", parties: parties,
	})
}

func leadConflictParties(ctx context.Context, firmID, contactID int64) ([]partyRow, bool, error) {
	parties, err := loadOpportunityParties(ctx, firmID, contactID)
	if err != nil || len(parties) > 0 {
		return parties, len(parties) > 0, err
	}
	hasProp, err := hasIssuedProposal(ctx, firmID, contactID)

	return parties, hasProp, err
}

const leadSubjectSQL = `SELECT c.name,
	COALESCE((c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date, ?) AS triage_date,
	(SELECT min(d.cnpj) FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id) AS document
	FROM contacts c WHERE c.firm_id = ? AND c.id = ?`

func hasIssuedProposal(ctx context.Context, firmID, contactID int64) (bool, error) {
	return db.SelectOne[bool](ctx,
		`SELECT EXISTS (SELECT 1 FROM proposals p JOIN opportunities o
		 ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
		 WHERE o.firm_id = ? AND o.contact_id = ? AND p.issuance IS NOT NULL)`, firmID, contactID)
}

func keepClientConflict(ctx context.Context, firmID, contactID int64, today date.Date) (bool, error) {
	hasEvidence, err := hasClientConflictEvidence(ctx, firmID, contactID)
	if err != nil || !hasEvidence {
		return false, err
	}
	subj, err := db.SelectOne[clientSubjectRow](ctx, clientSubjectSQL, today, firmID, contactID)
	if err != nil {
		return false, err
	}
	parties, err := loadClientParties(ctx, firmID, contactID)
	if err != nil {
		return false, err
	}

	return true, saveConflictRecord(ctx, conflictRecordInput{
		firmID: firmID, name: subj.Name, document: subj.Document, triageDate: subj.TriageDate,
		erasedOn: today, kind: "ex_cliente", parties: parties,
		engagementStart: &subj.StartYear, engagementEnd: &subj.EndYear,
	})
}

func hasClientConflictEvidence(ctx context.Context, firmID, contactID int64) (bool, error) {
	return db.SelectOne[bool](ctx, `SELECT
		EXISTS (SELECT 1 FROM opportunity_opposing_parties p JOIN opportunities o
			ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
			WHERE o.firm_id = ? AND o.contact_id = ?)
		OR EXISTS (SELECT 1 FROM legal_cases WHERE firm_id = ? AND contact_id = ?)`,
		firmID, contactID, firmID, contactID)
}

const clientSubjectSQL = `SELECT c.name,
	(c.created_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date AS triage_date,
	(SELECT min(d.cnpj) FROM domicilio_clients d WHERE d.firm_id = c.firm_id AND d.contact_id = c.id) AS document,
	LEAST(
		COALESCE((SELECT min(EXTRACT(YEAR FROM l.opened_on)::int) FROM legal_cases l WHERE l.firm_id = c.firm_id AND l.contact_id = c.id), e.end_year),
		COALESCE((SELECT min(EXTRACT(YEAR FROM l.created_at AT TIME ZONE 'America/Sao_Paulo')::int) FROM legal_cases l WHERE l.firm_id = c.firm_id AND l.contact_id = c.id), e.end_year),
		COALESCE((SELECT min(EXTRACT(YEAR FROM o.won_at AT TIME ZONE 'America/Sao_Paulo')::int) FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id), e.end_year),
		COALESCE((SELECT min(EXTRACT(YEAR FROM o.created_at AT TIME ZONE 'America/Sao_Paulo')::int) FROM opportunities o WHERE o.firm_id = c.firm_id AND o.contact_id = c.id), e.end_year),
		EXTRACT(YEAR FROM c.created_at AT TIME ZONE 'America/Sao_Paulo')::int, e.end_year
	) AS start_year,
	e.end_year
	FROM contacts c
	CROSS JOIN LATERAL (
		SELECT COALESCE(
			EXTRACT(YEAR FROM (SELECT max(l.closed_on) FROM legal_cases l WHERE l.firm_id = c.firm_id AND l.contact_id = c.id))::int,
			EXTRACT(YEAR FROM ?::date)::int
		) AS end_year
	) e
	WHERE c.firm_id = ? AND c.id = ?`

func loadOpportunityParties(ctx context.Context, firmID, contactID int64) ([]partyRow, error) {
	rows, err := db.Select[partyRow](ctx,
		`SELECT p.name, p.name_key, p.document FROM opportunity_opposing_parties p
		 JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
		 WHERE o.firm_id = ? AND o.contact_id = ? ORDER BY p.id`, firmID, contactID)
	if err != nil {
		return nil, err
	}

	return decryptPartyDocuments(ctx, rows)
}

func decryptPartyDocuments(ctx context.Context, rows []partyRow) ([]partyRow, error) {
	for i := range rows {
		if rows[i].Document == nil {
			continue
		}
		plain, err := crypt.DecryptString(ctx, *rows[i].Document)
		if err != nil {
			return nil, err
		}
		rows[i].Document = &plain
	}

	return rows, nil
}

func loadClientParties(ctx context.Context, firmID, contactID int64) ([]partyRow, error) {
	parties, err := loadOpportunityParties(ctx, firmID, contactID)
	if err != nil {
		return nil, err
	}
	caseParties, err := db.Select[string](ctx,
		`SELECT opposing_party FROM legal_cases
		 WHERE firm_id = ? AND contact_id = ? AND NOT is_sealed AND opposing_party IS NOT NULL ORDER BY id`,
		firmID, contactID)
	if err != nil {
		return nil, err
	}
	for _, name := range caseParties {
		if strings.TrimSpace(name) != "" {
			parties = append(parties, partyRow{Name: name, NameKey: crmconflicts.NormalizeName(name)})
		}
	}

	return parties, nil
}

func saveConflictRecord(ctx context.Context, in conflictRecordInput) error {
	subjName, err := crypt.EncryptString(ctx, in.name)
	if err != nil {
		return err
	}
	subjDoc, subjIdx, err := protectDocument(ctx, in.firmID, in.document)
	if err != nil {
		return err
	}
	oppJSON, namesEnc, err := encodeParties(ctx, in.firmID, in.parties)
	if err != nil {
		return err
	}
	_, err = db.Exec(ctx, insertConflictSQL,
		in.firmID, subjName, subjDoc, subjIdx, oppJSON, namesEnc,
		in.triageDate, in.erasedOn, in.purgeOn, in.kind, in.engagementStart, in.engagementEnd)

	return err
}

const insertConflictSQL = `INSERT INTO crm_conflict_records
	(firm_id, subject_name, subject_document, subject_document_index, opposing_parties, opposing_party_names,
	 triage_date, erased_on, purge_on, kind, engagement_start_year, engagement_end_year)
	VALUES (?, ?, ?, ?, ?::jsonb, ?, ?, ?, ?, ?, ?, ?)`

func encodeParties(ctx context.Context, firmID int64, parties []partyRow) (string, string, error) {
	items := make([]map[string]any, 0, len(parties))
	names := make([]string, 0, len(parties))
	for _, p := range parties {
		doc, idx, err := protectDocument(ctx, firmID, p.Document)
		if err != nil {
			return "", "", err
		}
		items = append(items, map[string]any{"name_key": p.NameKey, "document": doc, "document_index": idx})
		names = append(names, p.Name)
	}
	oppBytes, _ := json.Marshal(items)
	namesBytes, _ := json.Marshal(names)
	namesEnc, err := crypt.EncryptString(ctx, string(namesBytes))

	return string(oppBytes), namesEnc, err
}

func protectDocument(ctx context.Context, firmID int64, doc *string) (*string, *string, error) {
	if doc == nil {
		return nil, nil, nil
	}
	enc, err := crypt.EncryptString(ctx, *doc)
	if err != nil {
		return nil, nil, err
	}
	idx, err := crmconflicts.DocumentIndex(ctx, firmID, *doc)
	if err != nil {
		return nil, nil, err
	}

	return &enc, &idx, nil
}
