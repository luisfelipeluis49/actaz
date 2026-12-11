package credentials

import (
	"go.laravel.com/crypt"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
)

type cryptString = crypt.Encrypted[string]

// changes is the column set of an update and the names of the fields that
// actually changed, in the Rust order (portal_name, court_ref, legal_case_id,
// holder_user_id, notes, login, password). Names only, never values.
func changes(row *models.CourtCredential, form CredentialForm, court *string) (db.Values, []string) {
	values := db.Values{
		"portal_name": form.PortalName, "court_ref": court, "legal_case_id": form.LegalCaseID, "holder_user_id": form.HolderUserID,
	}
	fields := []string{}
	add := func(changed bool, name string) {
		if changed {
			fields = append(fields, name)
		}
	}
	add(row.PortalName != form.PortalName, "portal_name")
	add(!sameText(row.CourtRef, court), "court_ref")
	add(!sameID(row.LegalCaseID, form.LegalCaseID), "legal_case_id")
	add(!sameID(row.HolderUserID, form.HolderUserID), "holder_user_id")
	add(secretChanges(values, row, form), "notes")
	add(replaced(values, "login", filled(form.PortalLogin), row.Login.Value), "login")
	add(replaced(values, "password", filled(form.PortalPass), ""), "password")

	return values, fields
}

// secretChanges sets the notes column and reports whether the notes change.
func secretChanges(values db.Values, row *models.CourtCredential, form CredentialForm) bool {
	current := ""
	if row.Notes != nil {
		current = row.Notes.Value
	}
	next := current
	switch {
	case form.ClearNotes:
		next = ""
	case filled(form.PortalNotes) != "":
		next = filled(form.PortalNotes)
	}
	if next == "" {
		values["notes"] = nil
	} else {
		values["notes"] = next
	}

	return next != current
}

// replaced sets an encrypted column when a new value was typed and reports
// whether it differs from the stored one (always, for a password, which is
// never compared in the clear).
func replaced(values db.Values, column, typed, stored string) bool {
	if typed == "" {
		return false
	}
	values[column] = typed

	return stored == "" || typed != stored
}

func sameText(a, b *string) bool {
	return (a == nil && b == nil) || (a != nil && b != nil && *a == *b)
}

func sameID(a, b *int64) bool {
	return (a == nil && b == nil) || (a != nil && b != nil && *a == *b)
}
