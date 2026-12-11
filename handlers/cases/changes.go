package cases

import (
	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
)

// differ reports whether two optional values differ.
func differ[T comparable](a, b *T) bool {
	if a == nil || b == nil {
		return a != b
	}

	return *a != *b
}

type change struct {
	name    string
	differs bool
}

// changedFields names the fields an update changed, comparing the real text
// (decrypted for a sealed case). Never values (#28).
func changedFields(before, after *models.LegalCase) []string {
	old, now := legalcase.TextOf(before), legalcase.TextOf(after)
	checks := []change{
		{"case_type", before.CaseType != after.CaseType}, {"title", old.Title != now.Title},
		{"status", before.Status != after.Status}, {"case_number", differ(old.CaseNumber, now.CaseNumber)},
		{"subject", differ(old.Subject, now.Subject)}, {"opposing_party", differ(old.OpposingParty, now.OpposingParty)},
		{"description", differ(old.Description, now.Description)},
	}

	return named(append(checks, columnChanges(before, after)...))
}

func columnChanges(b, a *models.LegalCase) []change {
	return []change{
		{"court", differ(b.Court, a.Court)}, {"court_unit", differ(b.CourtUnit, a.CourtUnit)},
		{"district", differ(b.District, a.District)}, {"state", differ(b.State, a.State)},
		{"instance", differ(b.Instance, a.Instance)}, {"phase", differ(b.Phase, a.Phase)},
		{"practice_area", differ(b.PracticeArea, a.PracticeArea)},
		{"cause_value_cents", differ(b.CauseValueCents, a.CauseValueCents)},
		{"opened_on", differ(b.OpenedOn, a.OpenedOn)}, {"closed_on", differ(b.ClosedOn, a.ClosedOn)},
		{"contact_id", differ(b.ContactID, a.ContactID)},
		{"responsible_user_id", differ(b.ResponsibleUserID, a.ResponsibleUserID)},
	}
}

func named(checks []change) []string {
	names := []string{}
	for _, c := range checks {
		if c.differs {
			names = append(names, c.name)
		}
	}

	return names
}
