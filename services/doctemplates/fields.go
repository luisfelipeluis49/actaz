package doctemplates

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"strings"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/policies"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/money"
	"github.com/luisfelipeluis49/actaz/support/tenancy"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// Merge-field names in the fixed catalogue (ADR 0066).
const (
	FieldClientName        = "cliente.nome"
	FieldClientDocument    = "cliente.documento"
	FieldClientAddress     = "cliente.endereco"
	FieldCaseNumber        = "processo.numero"
	FieldCaseCourt         = "processo.tribunal"
	FieldCaseArea          = "processo.area"
	FieldCaseOpposingParty = "processo.parte_contraria"
	FieldLawyerName        = "advogado.nome"
	FieldLawyerOAB         = "advogado.oab"
	FieldFirmName          = "escritorio.nome"
	FieldFirmAddress       = "escritorio.endereco"
	FieldFirmOAB           = "escritorio.oab"
	FieldFirmCNPJ          = "escritorio.cnpj"
	FieldToday             = "data.hoje"
	FieldFeeContracted     = "honorarios.contratados"
)

// FieldSpec describes one allowed merge field.
type FieldSpec struct {
	Name   string
	Label  string
	Source string
}

// Fields is the fixed catalogue of merge fields a template may reference.
var Fields = []FieldSpec{
	{FieldClientName, "Nome do cliente", "contato"},
	{FieldClientDocument, "CPF/CNPJ do cliente (mascarado sem permissão)", "contato"},
	{FieldClientAddress, "Endereço do cliente", "não armazenado: preencher manualmente"},
	{FieldCaseNumber, "Número do processo", "processo visível"},
	{FieldCaseCourt, "Tribunal", "processo visível"},
	{FieldCaseArea, "Área de atuação", "processo visível"},
	{FieldCaseOpposingParty, "Parte contrária", "processo visível"},
	{FieldLawyerName, "Advogado responsável", "processo visível"},
	{FieldLawyerOAB, "OAB do advogado responsável", "processo visível"},
	{FieldFirmName, "Nome do escritório", "escritório"},
	{FieldFirmAddress, "Endereço do escritório", "escritório"},
	{FieldFirmOAB, "Inscrição do escritório", "escritório"},
	{FieldFirmCNPJ, "CNPJ do escritório", "não armazenado: preencher manualmente"},
	{FieldToday, "Data de hoje (dd/MM/yyyy)", "data"},
	{FieldFeeContracted, "Honorários contratados", "processo visível"},
}

// ManualOnly lists fields that no firm record stores yet and must be typed manually.
var ManualOnly = []string{FieldClientAddress, FieldFirmCNPJ}

// IsKnownField reports whether name is in the fixed merge-field catalogue.
func IsKnownField(name string) bool {
	for _, f := range Fields {
		if f.Name == name {
			return true
		}
	}

	return false
}

// CaseDataVisible reports whether the acting user may resolve merge fields from c.
func CaseDataVisible(ctx context.Context, userID int64, c *models.LegalCase) (bool, error) {
	if c.IsSealed {
		return false, nil
	}
	switch c.EffectiveConfidentiality() {
	case models.LevelSealed:
		return tenancy.Can(ctx, policies.PermissionAllCasesView, policies.PermissionSealedManage), nil
	case models.LevelConfidential:
		return canSeeConfidentialCaseData(ctx, userID, c)
	default:
		return true, nil
	}
}

func canSeeConfidentialCaseData(ctx context.Context, userID int64, c *models.LegalCase) (bool, error) {
	if (c.ResponsibleUserID != nil && *c.ResponsibleUserID == userID) ||
		tenancy.Can(ctx, policies.PermissionConfidentialViewAll, policies.PermissionAllCasesView) {
		return true, nil
	}
	member, err := legalcase.IsMember(ctx, c.ID, userID)
	if err != nil || member {
		return member, err
	}

	return hasActiveBreakGlass(ctx, c.FirmID, c.ID, userID)
}

func hasActiveBreakGlass(ctx context.Context, firmID, caseID, userID int64) (bool, error) {
	rows, err := db.Select[int64](ctx, `SELECT 1 FROM break_glass_requests
		WHERE firm_id = ? AND legal_case_id = ? AND requester_user_id = ?
		AND status = 'approved' AND expires_at IS NOT NULL AND expires_at > ? LIMIT 1`,
		firmID, caseID, userID, date.Now(ctx).UTC())

	return len(rows) > 0, err
}

// Resolved holds merge-field values and the visible subject records.
type Resolved struct {
	Values  Values
	Contact *models.Contact
	Case    *models.LegalCase
}

// Resolve resolves merge fields for a case/contact subject.
func Resolve(ctx context.Context, user *models.User, firmID int64, legalCaseID, contactID *int64, canSeeFullDoc bool) (Resolved, error) {
	c, contact, err := resolveSubjects(ctx, user, firmID, legalCaseID, contactID)
	if err != nil {
		return Resolved{}, err
	}
	values := Values{FieldToday: date.TodayIn(ctx, zone.Location).Format("02/01/2006")}
	if err := fillFirmValues(ctx, firmID, values); err != nil {
		return Resolved{}, err
	}
	if err := fillSubjectValues(ctx, user.ID, firmID, c, contact, canSeeFullDoc, values); err != nil {
		return Resolved{}, err
	}
	for _, field := range ManualOnly {
		delete(values, field)
	}

	return Resolved{Values: values, Contact: contact, Case: c}, nil
}

func resolveSubjects(ctx context.Context, user *models.User, firmID int64, legalCaseID, contactID *int64) (*models.LegalCase, *models.Contact, error) {
	c, err := resolveVisibleCase(ctx, legalCaseID)
	if err != nil {
		return nil, nil, err
	}
	effContactID, err := effectiveContactID(c, contactID)
	if err != nil {
		return nil, nil, err
	}
	contact, err := resolveVisibleContact(ctx, user, firmID, effContactID)

	return c, contact, err
}

func resolveVisibleCase(ctx context.Context, legalCaseID *int64) (*models.LegalCase, error) {
	if legalCaseID == nil {
		return nil, nil
	}

	return legalcase.FindVisible(ctx, *legalCaseID)
}

func effectiveContactID(c *models.LegalCase, explicit *int64) (*int64, error) {
	if explicit == nil && c != nil {
		return c.ContactID, nil
	}
	if explicit != nil && c != nil && c.ContactID != nil && *c.ContactID != *explicit {
		return nil, httperr.Field("contact_id", "O contato selecionado não pertence ao processo.")
	}

	return explicit, nil
}

func resolveVisibleContact(ctx context.Context, user *models.User, firmID int64, contactID *int64) (*models.Contact, error) {
	if contactID == nil {
		return nil, nil
	}
	contact, err := model.Query[models.Contact]().WhereEq("firm_id", firmID).WhereEq("id", *contactID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, httperr.NotFound()
	}
	if err != nil {
		return nil, err
	}
	if err := policies.ViewContact(&contact)(ctx, user); err != nil {
		return nil, httperr.NotFound()
	}

	return &contact, nil
}

type firmFieldRow struct {
	Name            string  `db:"name"`
	Address         *string `db:"address"`
	OabRegistration *string `db:"oab_registration"`
}

func fillFirmValues(ctx context.Context, firmID int64, values Values) error {
	row, err := db.SelectOne[firmFieldRow](ctx, "SELECT name, address, oab_registration FROM firms WHERE id = ?", firmID)
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	values[FieldFirmName] = row.Name
	insertOpt(values, FieldFirmAddress, row.Address)
	insertOpt(values, FieldFirmOAB, row.OabRegistration)

	return nil
}

func fillSubjectValues(ctx context.Context, userID, firmID int64, c *models.LegalCase, contact *models.Contact, canSeeFullDoc bool, values Values) error {
	if err := fillContactValues(ctx, firmID, contact, canSeeFullDoc, values); err != nil {
		return err
	}
	if c == nil {
		return nil
	}
	visible, err := CaseDataVisible(ctx, userID, c)
	if err != nil || !visible {
		return err
	}

	return fillCaseValues(ctx, firmID, c, values)
}

type taxDocRow struct {
	TaxDocument *crypt.Encrypted[string] `db:"tax_document_encrypted"`
}

func fillContactValues(ctx context.Context, firmID int64, contact *models.Contact, canSeeFullDoc bool, values Values) error {
	if contact == nil || contact.AnonymizedAt != nil {
		return nil
	}
	values[FieldClientName] = contact.Name
	row, err := db.SelectOne[taxDocRow](ctx,
		"SELECT tax_document_encrypted FROM contacts WHERE firm_id = ? AND id = ?", firmID, contact.ID)
	if err != nil || row.TaxDocument == nil {
		return err
	}
	shown := MaskDocument(row.TaxDocument.Value)
	if canSeeFullDoc {
		shown = row.TaxDocument.Value
	}
	values[FieldClientDocument] = shown

	return nil
}

func fillCaseValues(ctx context.Context, firmID int64, c *models.LegalCase, values Values) error {
	values[FieldCaseNumber] = derefOrEmpty(c.CaseNumber)
	insertOpt(values, FieldCaseCourt, c.Court)
	insertOpt(values, FieldCaseArea, c.PracticeArea)
	insertOpt(values, FieldCaseOpposingParty, c.OpposingParty)
	if c.ContractedFeeCents != nil {
		values[FieldFeeContracted] = money.FormatBRL(*c.ContractedFeeCents)
	}

	return fillResponsibleLawyer(ctx, firmID, c.ResponsibleUserID, values)
}

func fillResponsibleLawyer(ctx context.Context, firmID int64, lawyerID *int64, values Values) error {
	if lawyerID == nil {
		return nil
	}
	name, err := db.SelectOne[string](ctx, "SELECT name FROM users WHERE id = ?", *lawyerID)
	if err == nil {
		values[FieldLawyerName] = name
	} else if !errors.Is(err, sql.ErrNoRows) {
		return err
	}

	return fillLawyerOAB(ctx, firmID, *lawyerID, values)
}

func fillLawyerOAB(ctx context.Context, firmID, lawyerID int64, values Values) error {
	reg, err := model.Query[models.MemberOABRegistration]().
		WhereEq("firm_id", firmID).WhereEq("user_id", lawyerID).
		WhereEq("active", true).WhereEq("kind", models.OABPrincipal).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}
	if err != nil {
		return err
	}
	values[FieldLawyerOAB] = fmt.Sprintf("OAB/%s %s", reg.State, reg.Number)

	return nil
}

// MaskDocument masks a CPF/CNPJ to its last four characters.
func MaskDocument(document string) string {
	runes := []rune(document)
	if len(runes) > 4 {
		runes = runes[len(runes)-4:]
	}

	return "••••" + string(runes)
}

func insertOpt(values Values, field string, value *string) {
	if value != nil && strings.TrimSpace(*value) != "" {
		values[field] = *value
	}
}

func derefOrEmpty(v *string) string {
	if v == nil {
		return ""
	}

	return *v
}
