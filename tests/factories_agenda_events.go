package tests

import (
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
)

// agendaInsert runs an INSERT ... RETURNING id for the agenda factories.
func (f *Firm) agendaInsert(what, sql string, args ...any) int64 {
	f.T.Helper()

	ids, err := db.Select[agendaIDRow](f.Client.Context(), sql, args...)
	if err != nil {
		f.T.Fatalf("creating %s: %v", what, err)
	}

	return ids[0].ID
}

// AgendaHearing creates a hearing of a case (type "conciliation", virtual).
func (f *Firm) AgendaHearing(legalCaseID int64, responsible *int64, startsAt time.Time, status string) int64 {
	f.T.Helper()

	return f.agendaInsert("a hearing",
		`INSERT INTO hearings (firm_id, legal_case_id, responsible_user_id, hearing_type, starts_at, mode, status, created_at, updated_at)
		 VALUES (?, ?, ?, 'conciliation', ?, 'virtual', ?, now(), now()) RETURNING id`,
		f.Model.ID, legalCaseID, responsible, startsAt, status)
}

// AgendaExamination creates an expert examination of a case.
func (f *Firm) AgendaExamination(legalCaseID int64, at *time.Time, reportDue *date.Date, status string) int64 {
	f.T.Helper()

	return f.agendaInsert("an expert examination",
		`INSERT INTO expert_examinations (firm_id, legal_case_id, expert_name, examination_at, report_due_on, status, created_at, updated_at)
		 VALUES (?, ?, 'Perito', ?, ?, ?, now(), now()) RETURNING id`,
		f.Model.ID, legalCaseID, at, reportDue, status)
}

// AgendaPendingReview flags a deadline for review (#91) with a throwaway publication.
func (f *Firm) AgendaPendingReview(deadlineID int64) int64 {
	f.T.Helper()

	publication := f.agendaInsert("a publication",
		`INSERT INTO publications (firm_id, source, source_id, tribunal, availability_date, raw_text, raw_payload, content_sha256, status, first_seen_at, last_seen_at, created_at, updated_at)
		 VALUES (?, 'djen', ?, 'TJSP', current_date, 't', '{}', 'h', 'active', now(), now(), now(), now()) RETURNING id`,
		f.Model.ID, Unique("pub"))

	return f.agendaInsert("a review",
		`INSERT INTO publication_reviews (firm_id, publication_id, deadline_id, kind, status, previous_sha256, current_sha256, fatal_deadline_before, created_at, updated_at)
		 VALUES (?, ?, ?, 'cancelled', 'pending', 'a', 'b', current_date, now(), now()) RETURNING id`,
		f.Model.ID, publication, deadlineID)
}
