package tests

import (
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

// AgendaCase is a case row as the agenda tests need it. The cases module
// owns the real model; until it is ported this factory inserts the columns the
// agenda reads (docs/migration/agenda-gaps.md), under a name that cannot clash
// with the module's own LegalCase factory.
type AgendaCase struct {
	ID     int64
	FirmID int64
	Title  string
	Status string
	// Sealed makes a strict sealed case (Art. 189 CPC) whose real title is
	// encrypted in sealed_text; Title is then the secret and the stored
	// column holds the placeholder.
	Sealed bool
}

type agendaIDRow struct {
	ID int64 `db:"id"`
}

// AgendaCase creates an open, normal-confidentiality case in the firm.
func (f *Firm) AgendaCase(change ...func(*AgendaCase)) AgendaCase {
	f.T.Helper()

	row := AgendaCase{FirmID: f.Model.ID, Title: Unique("Ação"), Status: "active"}
	for _, apply := range change {
		apply(&row)
	}
	stored, sealedText := f.caseText(row)
	ids, err := db.Select[agendaIDRow](f.Client.Context(),
		`INSERT INTO legal_cases (firm_id, title, status, is_sealed, strict_seal, sealed_text, created_at, updated_at)
		 VALUES (?, ?, ?, ?, ?, ?, now(), now()) RETURNING id`,
		row.FirmID, stored, row.Status, row.Sealed, row.Sealed, sealedText)
	if err != nil {
		f.T.Fatalf("creating a case: %v", err)
	}
	row.ID = ids[0].ID

	return row
}

// caseText returns the title column and the sealed_text payload to store: the
// plain title, or the placeholder and the encrypted title of a sealed case.
func (f *Firm) caseText(row AgendaCase) (string, any) {
	if !row.Sealed {
		return row.Title, nil
	}
	payload, err := crypt.Encrypt(f.Client.Context(), map[string]any{"title": row.Title})
	if err != nil {
		f.T.Fatalf("sealing a case: %v", err)
	}

	return "Processo sigiloso", payload
}

// AgendaDeadline is a deadline row for the merged agenda.
type AgendaDeadline struct {
	ID          int64
	FirmID      int64
	LegalCaseID int64
	Soft, Fatal date.Date
	Completed   *time.Time
}

// AgendaDeadline creates a procedural deadline on the case.
func (f *Firm) AgendaDeadline(legalCaseID int64, soft, fatal date.Date, completed *time.Time) AgendaDeadline {
	f.T.Helper()

	ids, err := db.Select[agendaIDRow](f.Client.Context(),
		`INSERT INTO deadlines (firm_id, legal_case_id, kind, title, soft_deadline, fatal_deadline, completed_at, created_at, updated_at)
		 VALUES (?, ?, 'procedural', ?, ?, ?, ?, now(), now()) RETURNING id`,
		f.Model.ID, legalCaseID, Unique("Prazo"), soft, fatal, completed)
	if err != nil {
		f.T.Fatalf("creating a deadline: %v", err)
	}

	return AgendaDeadline{ID: ids[0].ID, FirmID: f.Model.ID, LegalCaseID: legalCaseID, Soft: soft, Fatal: fatal, Completed: completed}
}

// Task creates a todo task in the law area.
func (f *Firm) Task(change ...func(*models.Task)) models.Task {
	f.T.Helper()

	row := models.Task{FirmID: f.Model.ID, Area: "law", Title: Unique("Tarefa"), Status: models.TaskTodo}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}

// Appointment creates a one-hour appointment tomorrow in the law area.
func (f *Firm) Appointment(change ...func(*models.Appointment)) models.Appointment {
	f.T.Helper()

	start := time.Now().UTC().Add(24 * time.Hour)
	row := models.Appointment{
		FirmID: f.Model.ID, Area: "law", Title: Unique("Reunião"), StartsAt: start, EndsAt: start.Add(time.Hour),
	}
	for _, apply := range change {
		apply(&row)
	}

	return *Insert(f.T, f.Client, &row)
}

// AllowOnCase puts the member on the case's allow-list (case_members).
func (f *Firm) AllowOnCase(legalCaseID int64, m *Member) {
	f.T.Helper()

	_, err := db.Exec(f.Client.Context(),
		`INSERT INTO case_members (firm_id, legal_case_id, user_id, created_at, updated_at) VALUES (?, ?, ?, now(), now())`,
		f.Model.ID, legalCaseID, m.User.ID)
	if err != nil {
		f.T.Fatalf("allowing a member on a case: %v", err)
	}
}
