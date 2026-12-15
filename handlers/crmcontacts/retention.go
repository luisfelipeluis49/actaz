package crmcontacts

import (
	"encoding/json"

	"go.laravel.com/auth"
	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/inertia"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/services/crmretention"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
)

type conflictRecordRow struct {
	ID                 int64     `db:"id"`
	Kind               string    `db:"kind"`
	SubjectName        string    `db:"subject_name"`
	OpposingPartyNames string    `db:"opposing_party_names"`
	TriageDate         date.Date `db:"triage_date"`
	ErasedOn           date.Date `db:"erased_on"`
}

type conflictRecordProp struct {
	ID         int64     `json:"id"`
	Kind       string    `json:"kind"`
	Name       string    `json:"name"`
	Opponents  []string  `json:"opponents"`
	TriageDate date.Date `json:"triage_date"`
	ErasedOn   date.Date `json:"erased_on"`
}

// Erase handles POST /erp/crm/contatos/{id}/eliminacao.
func Erase(r *web.Request) *web.Response {
	if err := auth.Authorize(r, policies.EraseContact()); err != nil {
		return web.Fail(err)
	}
	contact, err := findContact(r)
	if err != nil {
		return web.Fail(err)
	}
	erased, err := crmretention.RequestErasure(r, contact.FirmID, contact.ID, models.CurrentUser(r).ID)
	if err != nil {
		return web.Fail(err)
	}
	if !erased {
		return web.Fail(httperr.Field("erasure",
			"Os dados são mantidos até o fim do prazo de retenção, conforme os arts. 7º, VI, e 16, I, da LGPD."))
	}
	inertia.ClearHistory(r)

	return web.Redirect("/erp/crm/contacts")
}

// ConflictRecords handles GET /erp/crm/registros-de-conflito.
func ConflictRecords(r *web.Request) *web.Response {
	return renderConflictRecords(r, nil)
}

// ShowConflictRecord handles GET /erp/crm/registros-de-conflito/{id}.
func ShowConflictRecord(r *web.Request) *web.Response {
	id, err := r.PathInt("id")
	if err != nil {
		return web.Fail(httperr.NotFound())
	}

	return renderConflictRecords(r, &id)
}

func renderConflictRecords(r *web.Request, id *int64) *web.Response {
	if err := auth.Authorize(r, policies.ViewCrmConflictRecords()); err != nil {
		return web.Fail(err)
	}
	firm := tenancy.From(r).Firm
	records, err := loadConflictRecords(r, firm.ID, id)
	if err != nil {
		return web.Fail(err)
	}
	inertia.EncryptHistory(r)

	return inertia.Render("Erp/Crm/ConflictRecords", inertia.Props{
		"firm": firm, "records": records,
	}).WithHeader("Cache-Control", "private, no-store")
}

func loadConflictRecords(r *web.Request, firmID int64, id *int64) ([]conflictRecordProp, error) {
	rows, err := db.Select[conflictRecordRow](r,
		`SELECT id, kind, subject_name, opposing_party_names, triage_date, erased_on
		 FROM crm_conflict_records WHERE firm_id = ? AND (?::bigint IS NULL OR id = ?)
		 ORDER BY erased_on DESC, id DESC`, firmID, id, id)
	if err != nil {
		return nil, err
	}
	if id != nil && len(rows) == 0 {
		return nil, httperr.NotFound()
	}

	return decodeConflictRecords(r, rows)
}

func decodeConflictRecords(r *web.Request, rows []conflictRecordRow) ([]conflictRecordProp, error) {
	out := make([]conflictRecordProp, 0, len(rows))
	for _, row := range rows {
		prop, err := decodeConflictRecord(r, row)
		if err != nil {
			return nil, err
		}
		out = append(out, prop)
	}

	return out, nil
}

func decodeConflictRecord(r *web.Request, row conflictRecordRow) (conflictRecordProp, error) {
	name, err := crypt.DecryptString(r, row.SubjectName)
	if err != nil {
		return conflictRecordProp{}, err
	}
	namesRaw, err := crypt.DecryptString(r, row.OpposingPartyNames)
	if err != nil {
		return conflictRecordProp{}, err
	}
	opponents := []string{}
	if err := json.Unmarshal([]byte(namesRaw), &opponents); err != nil {
		return conflictRecordProp{}, err
	}

	return conflictRecordProp{
		ID: row.ID, Kind: row.Kind, Name: name, Opponents: opponents,
		TriageDate: row.TriageDate, ErasedOn: row.ErasedOn,
	}, nil
}
