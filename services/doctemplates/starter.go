package doctemplates

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"strings"

	"go.laravel.com/db"
)

// StarterNote is the change note attached to all starter clauses and templates.
const StarterNote = "modelo inicial: revisar antes do uso"

// StarterPrefix prefixes all starter clause titles and template names.
const StarterPrefix = "Modelo inicial: "

type starterClause struct {
	slug     string
	category string
	title    string
	body     string
}

type starterTemplate struct {
	name         string
	documentType string
	source       string
}

var starterClauses = []starterClause{
	{
		slug: "FORO", category: "foro", title: "Foro",
		body: "Fica eleito o foro da comarca de domicílio do CONTRATANTE para dirimir quaisquer questões decorrentes deste instrumento, com renúncia a qualquer outro, por mais privilegiado que seja.",
	},
	{
		slug: "HONORARIOS", category: "honorarios", title: "Honorários contratados",
		body: "Pelos serviços contratados, o CONTRATANTE pagará ao CONTRATADO os honorários de {{honorarios.contratados}}, nas condições pactuadas em instrumento próprio.",
	},
	{
		slug: "CONFIDENCIALIDADE", category: "confidencialidade", title: "Sigilo das informações",
		body: "As partes obrigam-se a manter sigilo sobre as informações trocadas em razão deste instrumento, salvo quando a divulgação for exigida por lei ou por autoridade competente.",
	},
	{
		slug: "LGPD", category: "lgpd", title: "Proteção de dados pessoais",
		body: "O tratamento de dados pessoais observará a Lei nº 13.709/2018 (LGPD) e será limitado às finalidades deste instrumento.",
	},
	{
		slug: "PODERES", category: "procuracao", title: "Poderes da cláusula ad judicia",
		body: "O outorgado fica investido dos poderes da cláusula ad judicia, nos termos do art. 105 do Código de Processo Civil, para atuar no processo indicado, podendo praticar os atos necessários ao seu fiel cumprimento.",
	},
}

var starterTemplates = []starterTemplate{
	{
		name: "Procuração ad judicia (simples)", documentType: "power_of_attorney",
		source: "[Modelo inicial: revisar antes do uso]\n\nPROCURAÇÃO AD JUDICIA\n\nOUTORGANTE: {{cliente.nome}}, inscrito(a) no CPF/CNPJ nº {{cliente.documento}}, residente e domiciliado(a) em {{cliente.endereco}}.\n\nOUTORGADO: {{advogado.nome}}, inscrito(a) na {{advogado.oab}}, integrante de {{escritorio.nome}}, com endereço em {{escritorio.endereco}}.\n\n{{clausula:PODERES}}\n\n{{#se processo.numero}}Processo nº {{processo.numero}}{{/se}}{{#se processo.tribunal}}, em trâmite perante {{processo.tribunal}}{{/se}}.\n\n{{clausula:LGPD}}\n\nLocal e data: ____________________, {{data.hoje}}.\n\n____________________________________\n{{cliente.nome}}",
	},
	{
		name: "Contrato de honorários advocatícios", documentType: "contract",
		source: "[Modelo inicial: revisar antes do uso]\n\nCONTRATO DE HONORÁRIOS ADVOCATÍCIOS\n\nCONTRATANTE: {{cliente.nome}}, inscrito(a) no CPF/CNPJ nº {{cliente.documento}}, com endereço em {{cliente.endereco}}.\n\nCONTRATADO: {{escritorio.nome}}, inscrito(a) na {{escritorio.oab}}, com sede em {{escritorio.endereco}}, CNPJ {{escritorio.cnpj}}.\n\nOBJETO: prestação de serviços advocatícios{{#se processo.numero}} relativos ao processo nº {{processo.numero}}{{/se}}{{#se processo.tribunal}}, em trâmite perante {{processo.tribunal}}{{/se}}.\n\n{{clausula:HONORARIOS}}\n\n{{clausula:CONFIDENCIALIDADE}}\n\n{{clausula:LGPD}}\n\n{{clausula:FORO}}\n\nLocal e data: ____________________, {{data.hoje}}.\n\n____________________________________\n{{escritorio.nome}}",
	},
}

// StarterReport counts starter clauses and templates created in one Load call.
type StarterReport struct {
	ClausesCreated   uint32
	TemplatesCreated uint32
}

// Load idempotently creates neutral starter clauses and templates for a firm.
func Load(ctx context.Context, firmID, actorID int64) (StarterReport, error) {
	var report StarterReport
	clauseIDs, err := loadStarterClauses(ctx, firmID, actorID, &report)
	if err != nil {
		return StarterReport{}, err
	}
	if err := loadStarterTemplates(ctx, firmID, actorID, clauseIDs, &report); err != nil {
		return StarterReport{}, err
	}

	return report, nil
}

func loadStarterClauses(ctx context.Context, firmID, actorID int64, report *StarterReport) (map[string]int64, error) {
	clauseIDs := make(map[string]int64, len(starterClauses))
	for _, c := range starterClauses {
		id, created, err := ensureStarterClause(ctx, firmID, actorID, c)
		if err != nil {
			return nil, err
		}
		clauseIDs[c.slug] = id
		if created {
			report.ClausesCreated++
		}
	}

	return clauseIDs, nil
}

func ensureStarterClause(ctx context.Context, firmID, actorID int64, c starterClause) (int64, bool, error) {
	title := StarterPrefix + c.title
	if existing, found, err := existingClause(ctx, firmID, title); err != nil || found {
		return existing, false, err
	}
	note := StarterNote
	id, err := CreateClause(ctx, firmID, actorID, ClauseInput{
		Category: c.category, Title: title, Tags: "modelo inicial", Body: c.body, ChangeNote: &note,
	})

	return id, err == nil, err
}

func loadStarterTemplates(ctx context.Context, firmID, actorID int64, clauseIDs map[string]int64, report *StarterReport) error {
	for _, tmpl := range starterTemplates {
		created, err := ensureStarterTemplate(ctx, firmID, actorID, tmpl, clauseIDs)
		if err != nil {
			return err
		}
		if created {
			report.TemplatesCreated++
		}
	}

	return nil
}

func ensureStarterTemplate(ctx context.Context, firmID, actorID int64, tmpl starterTemplate, clauseIDs map[string]int64) (bool, error) {
	name := StarterPrefix + tmpl.name
	if exists, err := existingTemplate(ctx, firmID, name); err != nil || exists {
		return false, err
	}
	note := StarterNote
	src := replaceStarterClauses(tmpl.source, clauseIDs)
	_, err := CreateTemplate(ctx, firmID, actorID, TemplateInput{
		Name: name, DocumentType: tmpl.documentType, Source: src, ChangeNote: &note,
	})

	return err == nil, err
}

func replaceStarterClauses(source string, clauseIDs map[string]int64) string {
	for slug, id := range clauseIDs {
		source = strings.ReplaceAll(source, fmt.Sprintf("{{clausula:%s}}", slug), fmt.Sprintf("{{clausula:%d}}", id))
	}

	return source
}

func existingClause(ctx context.Context, firmID int64, title string) (int64, bool, error) {
	id, err := db.SelectOne[int64](ctx,
		"SELECT id FROM document_clauses WHERE firm_id = ? AND title = ? ORDER BY id LIMIT 1",
		firmID, title)
	if errors.Is(err, sql.ErrNoRows) {
		return 0, false, nil
	}

	return id, err == nil, err
}

func existingTemplate(ctx context.Context, firmID int64, name string) (bool, error) {
	_, err := db.SelectOne[int64](ctx,
		"SELECT id FROM document_templates WHERE firm_id = ? AND name = ? ORDER BY id LIMIT 1",
		firmID, name)
	if errors.Is(err, sql.ErrNoRows) {
		return false, nil
	}

	return err == nil, err
}
