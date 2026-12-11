package feature_test

import (
	"context"
	"testing"

	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

// refused runs a statement in a savepoint, so a constraint failure does not
// abort the test transaction, and reports whether the database refused it.
func refused(ctx context.Context, query string, args ...any) bool {
	err := db.Transaction(ctx, func(ctx context.Context) error {
		_, err := db.Exec(ctx, query, args...)

		return err
	})

	return err != nil
}

const secondWonStage = "INSERT INTO funnel_stages (firm_id, name, position, kind) VALUES (?, 'Outro ganho', 9, 'won')"

const stageNames = `SELECT string_agg(name || ':' || kind, ',' ORDER BY kind <> 'open', kind = 'lost', position)
	FROM funnel_stages WHERE firm_id = ?`

const defaultStages = "Novo:open,Triagem:open,Reunião:open,Proposta enviada:open,Ganho:won,Perdido:lost"

// A new firm gets the six default stages from the database trigger, and a
// second won stage violates the one-terminal-per-kind invariant.
func TestFunnelSeedsDefaultStagesForNewFirms(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()

	names, err := db.SelectOne[string](ctx, stageNames, firm.Model.ID)
	if err != nil {
		t.Fatal(err)
	}

	if names != defaultStages {
		t.Fatalf("stages = %q, want %q", names, defaultStages)
	}

	if !refused(ctx, secondWonStage, firm.Model.ID) {
		t.Fatal("a second won stage must be refused")
	}
}

// ADR 0024: the database allows at most three follow-ups per opportunity,
// numbered 1 to 3.
func TestTheDatabaseAllowsAtMostThreePerOpportunity(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	contact := firm.Contact()
	card := firm.Opportunity(contact)
	insert := func(sequence int) bool {
		return refused(firm.Client.Context(), insertFollowUp, firm.Model.ID, card.ID, contact.ID, sequence)
	}

	for sequence, want := range map[int]bool{1: false, 2: false, 3: false, 4: true, 0: true} {
		if insert(sequence) != want {
			t.Fatalf("sequence %d refused = %v, want %v", sequence, !want, want)
		}
	}

	if !insert(1) {
		t.Fatal("a repeated sequence must be refused")
	}
}

const insertFollowUp = `INSERT INTO follow_ups (firm_id, opportunity_id, contact_id, sequence, due_on)
	VALUES (?, ?, ?, ?, DATE '2027-03-10')`

// Skipped: the Rust test replays a Rust data migration over existing rows. The
// Go migrations are schema only (schema-diff.md), so there is nothing to run;
// the per-firm funnel rows come from the trigger the test above covers.
func TestFunnelBackfillsOnlyLeadsWithoutAnOpportunityInEachFirm(t *testing.T) {
	t.Skip("see docs/migration/crm-gaps.md: Rust-only data migration, no Go equivalent")
}

// Skipped for the same reason: a Rust migration that upgrades legacy consents.
func TestUpgradesLegacyContactsAcrossFirms(t *testing.T) {
	t.Skip("see docs/migration/crm-gaps.md: Rust-only data migration, no Go equivalent")
}

// The factory applies the caller's change func after its defaults.
func TestOpportunityFactoryHonoursTheChangeFunc(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	contact := firm.Contact()
	opportunity := firm.Opportunity(contact, func(o *models.Opportunity) {
		o.Title = "Título escolhido"
		o.PracticeArea = models.AreaFamilia
	})

	if opportunity.Title != "Título escolhido" || opportunity.PracticeArea != models.AreaFamilia || opportunity.StageID != firm.FirstOpenStage().ID {
		t.Fatalf("change func ignored: %+v", opportunity)
	}
}
