package seeders

import (
	"context"

	"go.laravel.com/db"
)

// stagnationDays is the firm-wide default before a stalled case raises an alert.
const stagnationDays = 60

// stagnationRule gives every firm without a firm-wide rule the 60-day default
// (#31). The unique index cannot see NULL practice areas, so the check is a
// NOT EXISTS.
func stagnationRule(ctx context.Context) error {
	_, err := db.Exec(ctx, `INSERT INTO stagnation_rules (firm_id, practice_area, days, created_at, updated_at)
		SELECT firms.id, NULL, ?, now(), now() FROM firms
		WHERE NOT EXISTS (SELECT 1 FROM stagnation_rules AS rule
			WHERE rule.firm_id = firms.id AND rule.practice_area IS NULL)`, stagnationDays)

	return err
}

const basicDocuments = `[
 {"label": "Documentos pessoais (RG/CPF)", "required": true, "kind": "documento"},
 {"label": "Comprovante de residência", "required": true, "kind": "documento"},
 {"label": "Declaração de hipossuficiência (se aplicável)", "required": false, "kind": "documento"}
]`

const writtenEngagement = `[
 {"label": "Registro da conferência jurídica de partes, OAB, objeto e escopo", "required": true, "kind": "tarefa"},
 {"label": "Registro da conferência jurídica de honorários, pagamento, custos, acordo, sucumbência, reajuste e rescisão", "required": true, "kind": "tarefa"},
 {"label": "Contrato de honorários assinado", "required": true, "kind": "documento"},
 {"label": "Procuração assinada", "required": true, "kind": "documento"}
]`

// intakeChecklists adds the two default checklist templates to every firm,
// matched by (firm_id, seed_key). Existing templates keep their edits.
func intakeChecklists(ctx context.Context) error {
	templates := []struct{ key, name, items string }{
		{"basic_documents", "Documentos iniciais", basicDocuments},
		{"written_engagement", "Formalização do atendimento", writtenEngagement},
	}

	for _, t := range templates {
		_, err := db.Exec(ctx, `INSERT INTO intake_checklist_templates (firm_id, name, items, seed_key)
			SELECT id, ?, ?::jsonb, ? FROM firms ON CONFLICT (firm_id, seed_key) DO NOTHING`,
			t.name, t.items, t.key)
		if err != nil {
			return err
		}
	}

	return nil
}
