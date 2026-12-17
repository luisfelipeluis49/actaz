package finance

import (
	"context"
	"strings"
	"unicode/utf8"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"

	"github.com/luisfelipeluis49/actaz/support/civilperiods"
	"github.com/luisfelipeluis49/actaz/support/collectiondates"
	"github.com/luisfelipeluis49/actaz/support/httperr"
)

const titleTextMessage = "Confira a descrição, o documento, o valor e o número de parcelas."

// ExpectedTitleNature is the category nature a title kind may use, "" when the kind is unknown.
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
		return 0, httperr.Field("description", titleTextMessage)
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
	encrypted, err := crypt.EncryptString(ctx, input.Description)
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
		return date.Date{}, httperr.Field("description", titleTextMessage)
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
	doc := input.DocumentNumber

	return doc != nil && (strings.TrimSpace(*doc) == "" || utf8.RuneCountInString(*doc) > 40)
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
	rows, err := db.Select[Category](ctx, `SELECT id, code, name, nature, active FROM finance_categories
		WHERE firm_id = ? AND id = ? AND active FOR SHARE`, firmID, categoryID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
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
	active, err := db.Select[bool](ctx, "SELECT active FROM finance_accounts WHERE firm_id = ? AND id = ? FOR SHARE", firmID, *accountID)
	if err != nil || len(active) == 0 {
		return notFoundOrErr(err)
	}
	if !active[0] {
		return httperr.Field("default_account_id", "Selecione uma conta ativa.")
	}

	return nil
}

func validateTitleLinks(ctx context.Context, firmID int64, contactID, caseID *int64) error {
	if contactID != nil {
		if err := requireRow(ctx, "SELECT id FROM contacts WHERE firm_id = ? AND id = ?", firmID, *contactID); err != nil {
			return err
		}
	}
	if caseID != nil {
		return requireRow(ctx, "SELECT id FROM legal_cases WHERE firm_id = ? AND id = ?", firmID, *caseID)
	}

	return nil
}

func insertInstallments(ctx context.Context, firmID int64, input NewTitle, encrypted string, due date.Date) ([]int64, error) {
	group, err := reversalGroup(ctx, int(input.Installments))
	if err != nil {
		return nil, err
	}
	ids := make([]int64, 0, input.Installments)
	installmentDue := due
	for idx := range input.Installments {
		amount := installmentAmount(input.AmountCents, int64(input.Installments), idx)
		id, err := insertOneTitle(ctx, firmID, input, titleRow{encrypted: encrypted, group: group, index: idx, amount: amount, due: installmentDue}, due)
		if err != nil {
			return nil, err
		}
		ids = append(ids, id)
		installmentDue = civilperiods.AddMonthsCC132(installmentDue, 1)
	}

	return ids, nil
}

func installmentAmount(total, count int64, idx int16) int64 {
	amount := total / count
	if idx == 0 {
		amount += total % count
	}

	return amount
}

type titleRow struct {
	encrypted string
	group     *string
	index     int16
	amount    int64
	due       date.Date
}

func insertOneTitle(ctx context.Context, firmID int64, input NewTitle, row titleRow, firstDue date.Date) (int64, error) {
	var index, total *int16
	if input.Installments > 1 {
		i, tot := row.index+1, input.Installments
		index, total = &i, &tot
	}
	id, err := db.SelectOne[int64](ctx, `INSERT INTO finance_titles (firm_id, kind, category_id, default_account_id, description,
		document_number, issued_on, due_on, competence_month, amount_cents, installment_group_id,
		installment_index, installment_total, created_by)
		VALUES (?, ?, ?, ?, ?, ?, ?::date, ?::date, ?::date, ?, ?::uuid, ?, ?, ?) RETURNING id`,
		firmID, input.Kind, input.CategoryID, input.DefaultAccountID, row.encrypted, input.DocumentNumber,
		input.IssuedOn, row.due.String(), input.CompetenceMonth, row.amount, row.group, index, total, input.CreatedBy)
	if err != nil {
		return 0, err
	}

	return id, afterTitleInsert(ctx, firmID, id, input, firstDue)
}

func afterTitleInsert(ctx context.Context, firmID, titleID int64, input NewTitle, firstDue date.Date) error {
	if input.ContactID != nil || input.LegalCaseID != nil {
		if _, err := db.Exec(ctx, "INSERT INTO finance_title_links (firm_id, title_id, contact_id, legal_case_id) VALUES (?, ?, ?, ?)",
			firmID, titleID, input.ContactID, input.LegalCaseID); err != nil {
			return err
		}
	}
	if input.Kind == "receber" {
		if err := initReceivableCollection(ctx, firmID, titleID, firstDue, input.ContactID); err != nil {
			return err
		}
	}

	return AuditTx(ctx, firmID, input.AuditUserID, "finance.title.created", "FinanceTitle", &titleID, map[string]any{"kind": input.Kind})
}

type reminderContact struct {
	ContactType string  `db:"contact_type"`
	Email       *string `db:"email"`
	Phone       *string `db:"phone"`
	Timezone    string  `db:"timezone"`
}

// initReceivableCollection opens the title's charge settings and schedules the default reminders from the first due date.
func initReceivableCollection(ctx context.Context, firmID, titleID int64, due date.Date, contactID *int64) error {
	if _, err := db.Exec(ctx, "INSERT INTO finance_title_charges (firm_id, title_id) VALUES (?, ?) ON CONFLICT (firm_id, title_id) DO NOTHING", firmID, titleID); err != nil {
		return err
	}
	if contactID == nil {
		return nil
	}
	rows, err := db.Select[reminderContact](ctx, "SELECT contact_type, email, phone, timezone FROM contacts WHERE firm_id = ? AND id = ?", firmID, *contactID)
	if err != nil || len(rows) == 0 {
		return notFoundOrErr(err)
	}

	return scheduleReminders(ctx, firmID, titleID, due, rows[0])
}

func scheduleReminders(ctx context.Context, firmID, titleID int64, due date.Date, contact reminderContact) error {
	status := "sem_destinatario"
	if contact.ContactType == "client" {
		status = "agendada"
	}
	channels := map[string]bool{"email": contact.Email != nil, "whatsapp": contact.Phone != nil}
	for _, offset := range collectiondates.DefaultReminderOffsets {
		day := collectiondates.NextReminderDate(due.AddDays(int(offset)))
		for _, name := range []string{"email", "whatsapp"} {
			if !channels[name] {
				continue
			}
			if err := insertReminder(ctx, firmID, titleID, offset, name, day.String(), contact.Timezone, status); err != nil {
				return err
			}
		}
	}

	return nil
}

func insertReminder(ctx context.Context, firmID, titleID int64, offset int16, channel, day, zone, status string) error {
	_, err := db.Exec(ctx, `INSERT INTO collection_reminders (firm_id, title_id, offset_days, channel, timezone, scheduled_at, status)
		VALUES (?, ?, ?, ?, ?, ((?::date + time '09:00') AT TIME ZONE ?), ?)`,
		firmID, titleID, offset, channel, zone, day, zone, status)

	return err
}

func notFoundOrErr(err error) error {
	if err != nil {
		return err
	}

	return httperr.NotFound()
}
