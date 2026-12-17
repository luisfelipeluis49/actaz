package finance

import (
	"context"
	"strings"
	"time"
	"unicode/utf8"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/httperr"
)

// ExpectedTitleNature returns the expected finance_categories.nature for a title kind & category code.
func ExpectedTitleNature(kind, categoryCode string) (string, bool) {
	if categoryCode == "sucumbencia_devida_advogado" || categoryCode == "sucumbencia_pendente_rateio" {
		return "passivo_terceiros", true
	}
	switch kind {
	case "pagar":
		return "despesa", true
	case "receber":
		return "receita", true
	default:
		return "", false
	}
}

// CreateTitles creates one or more installment titles in a transaction.
func CreateTitles(ctx context.Context, firmID int64, input NewTitle) ([]int64, error) {
	return db.TransactionValue(ctx, func(ctx context.Context) ([]int64, error) {
		return CreateTitlesTx(ctx, firmID, input)
	})
}

// CreateTitleInTransaction creates a single title inside a caller-owned transaction.
func CreateTitleInTransaction(ctx context.Context, firmID int64, input NewTitle) (int64, error) {
	if input.Installments != 1 {
		return 0, httperr.Field("description", "Confira a descrição, o documento, o valor e o número de parcelas.")
	}
	ids, err := CreateTitlesTx(ctx, firmID, input)
	if err != nil || len(ids) == 0 {
		return 0, err
	}

	return ids[0], nil
}

// CreateTitlesTx creates titles inside an active transaction.
func CreateTitlesTx(ctx context.Context, firmID int64, input NewTitle) ([]int64, error) {
	due, err := validateNewTitle(input)
	if err != nil {
		return nil, err
	}
	encrypted, err := encryptString(ctx, input.Description)
	if err != nil {
		return nil, err
	}
	if err := LockFirm(ctx, firmID); err != nil {
		return nil, err
	}
	if err := validateTitleRefs(ctx, firmID, input); err != nil {
		return nil, err
	}

	return insertInstallments(ctx, firmID, input, encrypted, due)
}

func validateNewTitle(input NewTitle) (date.Date, error) {
	if input.Installments < 1 || input.Installments > 60 {
		return date.Date{}, httperr.Field("installments", "Informe de 1 a 60 parcelas.")
	}
	if input.AmountCents < int64(input.Installments) {
		return date.Date{}, httperr.Field("installments", "O valor total deve permitir pelo menos R$ 0,01 em cada parcela.")
	}
	if invalidTitleText(input) {
		return date.Date{}, httperr.Field("description", "Confira a descrição, o documento, o valor e o número de parcelas.")
	}
	due, err := date.Parse(input.DueOn)
	if err != nil {
		return date.Date{}, httperr.Field("due_on", "Informe uma data de vencimento válida.")
	}

	return due, nil
}

func invalidTitleText(input NewTitle) bool {
	if strings.TrimSpace(input.Description) == "" || utf8.RuneCountInString(input.Description) > 140 || input.AmountCents <= 0 {
		return true
	}
	if input.DocumentNumber != nil && (strings.TrimSpace(*input.DocumentNumber) == "" || utf8.RuneCountInString(*input.DocumentNumber) > 40) {
		return true
	}

	return false
}

func validateTitleRefs(ctx context.Context, firmID int64, input NewTitle) error {
	if err := validateTitleCategory(ctx, firmID, input.Kind, input.CategoryID); err != nil {
		return err
	}
	if err := validateTitleAccount(ctx, firmID, input.DefaultAccountID); err != nil {
		return err
	}

	return validateTitleLinks(ctx, firmID, input.ContactID, input.LegalCaseID)
}

func validateTitleCategory(ctx context.Context, firmID int64, kind string, categoryID int64) error {
	type catRow struct {
		Nature string `db:"nature"`
		Code   string `db:"code"`
	}
	rows, err := db.Select[catRow](ctx, "SELECT nature, code FROM finance_categories WHERE firm_id = ? AND id = ? AND active FOR SHARE", firmID, categoryID)
	if err != nil {
		return err
	}
	if len(rows) == 0 {
		return httperr.NotFound()
	}
	expected, ok := ExpectedTitleNature(kind, rows[0].Code)
	if !ok || rows[0].Nature != expected {
		return httperr.Field("category_id", "Selecione uma categoria ativa e compatível com o título.")
	}

	return nil
}

func validateTitleAccount(ctx context.Context, firmID int64, accountID *int64) error {
	if accountID == nil {
		return nil
	}
	type accRow struct {
		Active bool `db:"active"`
	}
	rows, err := db.Select[accRow](ctx, "SELECT active FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, *accountID)
	if err != nil {
		return err
	}
	if len(rows) == 0 {
		return httperr.NotFound()
	}
	if !rows[0].Active {
		return httperr.Field("default_account_id", "Selecione uma conta ativa.")
	}

	return nil
}

func validateTitleLinks(ctx context.Context, firmID int64, contactID, caseID *int64) error {
	type idRow struct {
		ID int64 `db:"id"`
	}
	if contactID != nil {
		rows, err := db.Select[idRow](ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ?", firmID, *contactID)
		if err != nil || len(rows) == 0 {
			return notFoundOrErr(err)
		}
	}
	if caseID != nil {
		rows, err := db.Select[idRow](ctx, "SELECT id FROM legal_cases WHERE firm_id = ? AND id = ?", firmID, *caseID)
		if err != nil || len(rows) == 0 {
			return notFoundOrErr(err)
		}
	}

	return nil
}

func insertInstallments(ctx context.Context, firmID int64, input NewTitle, encrypted string, due date.Date) ([]int64, error) {
	groupID, err := newInstallmentGroup(ctx, input.Installments)
	if err != nil {
		return nil, err
	}
	base := input.AmountCents / int64(input.Installments)
	rem := input.AmountCents % int64(input.Installments)
	ids := make([]int64, 0, input.Installments)
	curDue := due
	for idx := range input.Installments {
		amt := base
		if idx == 0 {
			amt += rem
		}
		id, err := insertOneTitle(ctx, firmID, input, encrypted, groupID, idx, amt, curDue)
		if err != nil {
			return nil, err
		}
		ids = append(ids, id)
		curDue = addMonthsCC132(curDue, 1)
	}

	return ids, nil
}

func newInstallmentGroup(ctx context.Context, installments int16) (*string, error) {
	if installments <= 1 {
		return nil, nil
	}
	type uuidRow struct {
		ID string `db:"id"`
	}
	rows, err := db.Select[uuidRow](ctx, "SELECT gen_random_uuid()::text AS id")
	if err != nil || len(rows) == 0 {
		return nil, err
	}

	return &rows[0].ID, nil
}

func insertOneTitle(ctx context.Context, firmID int64, input NewTitle, encrypted string, groupID *string, idx int16, amt int64, due date.Date) (int64, error) {
	var instIdx, instTotal *int16
	if input.Installments > 1 {
		i, tot := idx+1, input.Installments
		instIdx, instTotal = &i, &tot
	}
	type idRow struct {
		ID int64 `db:"id"`
	}
	rows, err := db.Select[idRow](ctx, `INSERT INTO finance_titles (firm_id, kind, category_id, default_account_id, description,
		document_number, issued_on, due_on, competence_month, amount_cents, installment_group_id,
		installment_index, installment_total, created_by)
		VALUES (?, ?, ?, ?, ?, ?, ?::date, ?::date, ?::date, ?, ?::uuid, ?, ?, ?) RETURNING id`,
		firmID, input.Kind, input.CategoryID, input.DefaultAccountID, encrypted, input.DocumentNumber,
		input.IssuedOn, due.String(), input.CompetenceMonth, amt, groupID, instIdx, instTotal, input.CreatedBy)
	if err != nil || len(rows) == 0 {
		return 0, err
	}

	return afterTitleInsert(ctx, firmID, rows[0].ID, input, due)
}

func afterTitleInsert(ctx context.Context, firmID, titleID int64, input NewTitle, due date.Date) (int64, error) {
	if input.ContactID != nil || input.LegalCaseID != nil {
		if _, err := db.Exec(ctx, "INSERT INTO finance_title_links (firm_id, title_id, contact_id, legal_case_id) VALUES (?, ?, ?, ?)",
			firmID, titleID, input.ContactID, input.LegalCaseID); err != nil {
			return 0, err
		}
	}
	if input.Kind == "receber" {
		if err := initReceivableCollection(ctx, firmID, titleID, due, input.ContactID); err != nil {
			return 0, err
		}
	}
	err := AuditTx(ctx, firmID, input.AuditUserID, "finance.title.created", "FinanceTitle", &titleID, map[string]any{"kind": input.Kind})

	return titleID, err
}

func initReceivableCollection(ctx context.Context, firmID, titleID int64, due date.Date, contactID *int64) error {
	if _, err := db.Exec(ctx, "INSERT INTO finance_title_charges (firm_id, title_id) VALUES (?, ?) ON CONFLICT (firm_id, title_id) DO NOTHING", firmID, titleID); err != nil {
		return err
	}
	if contactID == nil {
		return nil
	}
	type contactRow struct {
		ContactType string  `db:"contact_type"`
		Email       *string `db:"email"`
		Phone       *string `db:"phone"`
		Timezone    string  `db:"timezone"`
	}
	rows, err := db.Select[contactRow](ctx, "SELECT contact_type, email, phone, timezone FROM contacts WHERE firm_id = ? AND id = ?", firmID, *contactID)
	if err != nil {
		return err
	}
	if len(rows) == 0 {
		return httperr.NotFound()
	}

	return scheduleReminders(ctx, firmID, titleID, due, rows[0].ContactType, rows[0].Timezone, rows[0].Email != nil, rows[0].Phone != nil)
}

func scheduleReminders(ctx context.Context, firmID, titleID int64, due date.Date, contactType, tz string, hasEmail, hasPhone bool) error {
	status := "sem_destinatario"
	if contactType == "client" {
		status = "agendada"
	}
	for _, offset := range []int{-3, 0, 5, 15, 30} {
		remDate := due.AddDays(offset)
		for _, ch := range []struct {
			name string
			ok   bool
		}{{"email", hasEmail}, {"whatsapp", hasPhone}} {
			if !ch.ok {
				continue
			}
			if _, err := db.Exec(ctx, `INSERT INTO collection_reminders (firm_id, title_id, offset_days, channel, timezone, scheduled_at, status)
				VALUES (?, ?, ?, ?, ?, ((?::date + time '09:00') AT TIME ZONE ?), ?)`,
				firmID, titleID, offset, ch.name, tz, remDate.String(), tz, status); err != nil {
				return err
			}
		}
	}

	return nil
}

func addMonthsCC132(d date.Date, months int) date.Date {
	t := d.In(time.UTC)
	y, m, day := t.Date()
	total := int(m) - 1 + months
	ny := y + total/12
	nm := time.Month(total%12 + 1)
	lastDay := time.Date(ny, nm+1, 0, 0, 0, 0, 0, time.UTC).Day()
	if day > lastDay {
		day = lastDay
	}

	return date.Of(time.Date(ny, nm, day, 0, 0, 0, 0, time.UTC))
}

func encryptString(ctx context.Context, s string) (string, error) {
	enc, err := crypt.From(ctx)
	if err != nil {
		return "", err
	}

	return crypt.NewEncrypted(s).Encrypt(enc)
}

func notFoundOrErr(err error) error {
	if err != nil {
		return err
	}

	return httperr.NotFound()
}
