package legalcase

import (
	"context"
	"sync"

	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
)

// SealHook is another module's reaction to a case being sealed or unsealed
// (Rust LegalCase::write_text): its publications and filing proofs are
// re-encrypted or restored, its RAG chunks, agent runs and document validations
// are scrubbed, its portal access is switched off. The owning module registers
// its hook at start-up; the cases module knows none of them.
type SealHook func(ctx context.Context, firmID, caseID int64, sealed bool) error

var (
	hooksMu sync.Mutex
	hooks   []SealHook
)

// OnSealChange registers a hook. Hooks run inside the sealing transaction, in
// registration order, whenever a case is sealed, unsealed or written while it
// stays sealed.
func OnSealChange(h SealHook) {
	hooksMu.Lock()
	defer hooksMu.Unlock()

	hooks = append(hooks, h)
}

func runHooks(ctx context.Context, firmID, caseID int64, sealed bool) error {
	hooksMu.Lock()
	registered := append([]SealHook(nil), hooks...)
	hooksMu.Unlock()
	for _, h := range registered {
		if err := h(ctx, firmID, caseID, sealed); err != nil {
			return err
		}
	}

	return nil
}

// WriteText stores text (and the sealed flag) through StoredText: plain columns,
// or the placeholder plus ciphertext. Sealing a case makes it strict by default
// (owner decision, ADR 0017); unsealing turns strict secrecy off. A sealed case
// never has the client portal on. Callers log `legal_case.sealed` /
// `legal_case.unsealed` and `legal_case.strict_seal_disabled` themselves.
func WriteText(ctx context.Context, c *models.LegalCase, text models.CaseText, sealed bool) error {
	stored, err := StoredText(ctx, c.FirmID, text, sealed)
	if err != nil {
		return err
	}
	was := c.IsSealed
	values := sealedValues(c, stored, sealed, was)
	err = db.Transaction(ctx, func(ctx context.Context) error {
		if err := model.Update(ctx, c, values); err != nil {
			return err
		}
		if !sealed && !was {
			return nil
		}

		return runHooks(ctx, c.FirmID, c.ID, sealed)
	})

	return err
}

// sealedValues is the column set one WriteText writes.
func sealedValues(c *models.LegalCase, s Stored, sealed, was bool) db.Values {
	values := db.Values{
		"is_sealed":             sealed,
		"confidentiality_level": levelAfter(c, sealed, was),
		"strict_seal":           sealed && (c.StrictSeal || !was),
		"portal_enabled":        !sealed && c.PortalEnabled,
		"title":                 s.Title,
		"case_number":           s.CaseNumber,
		"subject":               s.Subject,
		"opposing_party":        s.OpposingParty,
		"description":           s.Description,
		"case_number_index":     s.CaseNumberIndex,
	}
	withSealedText(values, s, sealed)
	if sealed && !was && c.SecrecyLiftedOn != nil {
		clearLifting(values)
	}

	return values
}

// withSealedText stores the encrypted text and drops the cached portal summary
// while sealed.
func withSealedText(values db.Values, s Stored, sealed bool) {
	values["sealed_text"] = nilIfAbsent(s.SealedText)
	if sealed {
		values["portal_status_summary_encrypted"] = nil
	}
}

// clearLifting: sealing again starts a new secrecy, so a previous lifting no
// longer applies (#105).
func clearLifting(values db.Values) {
	values["secrecy_lifted_on"], values["secrecy_lifted_by_user_id"], values["secrecy_lift_decision"] = nil, nil, nil
}

func levelAfter(c *models.LegalCase, sealed, was bool) string {
	switch {
	case sealed:
		return models.LevelSealed
	case was:
		return models.LevelNormal
	default:
		return c.ConfidentialityLevel
	}
}

// Seal encrypts the case's text and puts the actor and the responsible lawyer on
// the allow-list.
func Seal(ctx context.Context, c *models.LegalCase, actorID int64) error {
	if err := WriteText(ctx, c, TextOf(c), true); err != nil {
		return err
	}

	return AddInitialMembers(ctx, c, actorID)
}

// AddInitialMembers puts whoever sealed the case and its responsible lawyer on
// the allow-list (#28).
func AddInitialMembers(ctx context.Context, c *models.LegalCase, actorID int64) error {
	if err := AddMember(ctx, c.FirmID, c.ID, actorID, &actorID); err != nil {
		return err
	}
	if c.ResponsibleUserID == nil {
		return nil
	}

	return AddMember(ctx, c.FirmID, c.ID, *c.ResponsibleUserID, &actorID)
}

// Unseal moves the text back to the plain columns. The allow-list rows are kept
// (unused while unsealed) so sealing again restores the same members; see
// docs/domain/sealed-cases.md.
func Unseal(ctx context.Context, c *models.LegalCase) error {
	return WriteText(ctx, c, TextOf(c), false)
}

// nilIfAbsent is a NULL for no sealed text and the text itself (to be encrypted)
// otherwise; a typed nil pointer would not read as NULL.
func nilIfAbsent(text *models.CaseText) any {
	if text == nil {
		return nil
	}

	return *text
}
