package seeders

import (
	"context"

	fw "go.laravel.com/config"
	"go.laravel.com/db"
)

const demoContactEmail = "triagem-demo@example.test"

// demoOpportunity gives the supervised demo lawyer one sample opportunity.
// It runs only in local: tests create their own CRM records, and production
// has no demo users. An existing demo contact or opportunity is left alone.
func demoOpportunity(ctx context.Context) error {
	if fw.From(ctx).App.Env != fw.Local {
		return nil
	}

	if err := demoContact(ctx); err != nil {
		return err
	}

	_, err := db.Exec(ctx, `INSERT INTO opportunities
			(firm_id, contact_id, stage_id, title, responsible_member_id, assistant_membership_id)
		SELECT assistant.firm_id, contact.id, stage.id, 'Triagem supervisionada',
			assistant.supervisor_membership_id, assistant.id
		FROM firm_user AS assistant
		JOIN users ON users.id = assistant.user_id AND users.email = ?
		JOIN contacts AS contact ON contact.firm_id = assistant.firm_id AND contact.email = ?
		JOIN LATERAL (SELECT id FROM funnel_stages WHERE firm_id = assistant.firm_id AND kind = 'open'
			ORDER BY position LIMIT 1) AS stage ON true
		WHERE assistant.supervisor_membership_id IS NOT NULL
			AND NOT EXISTS (SELECT 1 FROM opportunities
				WHERE opportunities.firm_id = assistant.firm_id AND opportunities.contact_id = contact.id)`,
		supervisedEmail, demoContactEmail)

	return err
}

// SeedSupervisionOpportunity seeds the demo supervision opportunity once for the given firm/members.
func SeedSupervisionOpportunity(ctx context.Context, firmID, supervisorID, assistantID int64) error {
	_, err := db.Exec(ctx, `INSERT INTO contacts
			(firm_id, name, email, contact_type, status, source, created_at, updated_at)
		SELECT ?, 'Contato de demonstração', ?, 'lead', 'active', 'manual', now(), now()
		WHERE NOT EXISTS (SELECT 1 FROM contacts WHERE firm_id = ? AND email = ?)`,
		firmID, demoContactEmail, firmID, demoContactEmail)
	if err != nil {
		return err
	}

	_, err = db.Exec(ctx, `INSERT INTO opportunities
			(firm_id, contact_id, stage_id, title, responsible_member_id, assistant_membership_id)
		SELECT ?, contact.id, stage.id, 'Triagem supervisionada', ?, ?
		FROM contacts AS contact
		JOIN LATERAL (SELECT id FROM funnel_stages WHERE firm_id = ? AND kind = 'open'
			ORDER BY position LIMIT 1) AS stage ON true
		WHERE contact.firm_id = ? AND contact.email = ?
			AND NOT EXISTS (SELECT 1 FROM opportunities
				WHERE opportunities.firm_id = ? AND opportunities.contact_id = contact.id)`,
		firmID, supervisorID, assistantID, firmID, firmID, demoContactEmail, firmID)

	return err
}

func demoContact(ctx context.Context) error {
	_, err := db.Exec(ctx, `INSERT INTO contacts
			(firm_id, name, email, contact_type, status, source, created_at, updated_at)
		SELECT firms.id, 'Contato de demonstração', ?, 'lead', 'active', 'manual', now(), now()
		FROM firms WHERE firms.slug = ? AND NOT EXISTS (SELECT 1 FROM contacts
			WHERE contacts.firm_id = firms.id AND contacts.email = ?)`,
		demoContactEmail, demoFirmSlug, demoContactEmail)

	return err
}
