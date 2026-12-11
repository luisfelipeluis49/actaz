package feature_test

import (
	"fmt"
	"net/url"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/sealed"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	sealedTitle  = "Guarda do menor Joaquim"
	sealedNumber = "1000123-35.2024.8.26.0100"
	sealedDigits = "10001233520248260100"
	sealedMatter = "Guarda e alimentos"
	sealedParty  = "Genitora Beatriz"
	sealedNotes  = "Relatório psicossocial sigiloso"
)

var sealedSecrets = []string{sealedTitle, sealedNumber, sealedMatter, sealedParty, sealedNotes}

func wantNoSealedText(t testing.TB, text string) {
	t.Helper()

	for _, secret := range sealedSecrets {
		if strings.Contains(text, secret) {
			t.Fatalf("a sealed value leaked into %.80q", text)
		}
	}
}

func sealedForm(title string, seal bool) url.Values {
	form := url.Values{"case_type": {"judicial"}, "title": {title}, "status": {"active"}, "case_number": {sealedDigits},
		"subject": {sealedMatter}, "opposing_party": {sealedParty}, "description": {sealedNotes}}
	if seal {
		form.Set("is_sealed", "1")
	}

	return form
}

// secretCase is a sealed case of the firm whose allow-list is its admin.
func secretCase(firm *tests.Firm, admin *tests.Member, change ...func(*models.LegalCase)) models.LegalCase {
	return firm.SealedCase(admin, append([]func(*models.LegalCase){func(c *models.LegalCase) {
		c.Title, c.CaseNumber, c.Subject, c.OpposingParty, c.Description = sealedTitle, ptr(sealedNumber), ptr(sealedMatter), ptr(sealedParty), ptr(sealedNotes)
	}}, change...)...)
}

type rawCase struct {
	Title         string  `db:"title"`
	CaseNumber    *string `db:"case_number"`
	Subject       *string `db:"subject"`
	OpposingParty *string `db:"opposing_party"`
	Description   *string `db:"description"`
	SealedText    *string `db:"sealed_text"`
}

// wantCiphertextOnly checks the columns the database holds: a placeholder title,
// no plain text, and a ciphertext.
func wantCiphertextOnly(t testing.TB, firm *tests.Firm, id int64) string {
	t.Helper()

	rows, err := db.Select[rawCase](firm.Client.Context(),
		"SELECT title, case_number, subject, opposing_party, description, sealed_text FROM legal_cases WHERE id = ?", id)
	if err != nil || len(rows) != 1 {
		t.Fatalf("raw case: %v", err)
	}
	row := rows[0]
	if row.Title != models.SealedTitle || row.CaseNumber != nil || row.Subject != nil || row.OpposingParty != nil || row.Description != nil || row.SealedText == nil {
		t.Fatalf("a sealed case must keep a placeholder title and only ciphertext: %+v", row)
	}
	raw := fmt.Sprintf("%+v", row)
	wantNoSealedText(t, raw)

	return raw
}

func TestSealingFromTheFormEncryptsTheTextAndFillsTheAllowList(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.Lawyer()
	form := sealedForm("Inventário sigiloso", true)
	form.Set("responsible_user_id", strconv.FormatInt(lawyer.User.ID, 10))
	admin.Client().WithoutRedirects().Post(casesPath, form).AssertFound()

	created := caseWith(t, firm, "is_sealed = true")
	wantEncryptedTitle(t, firm, created)
	for _, member := range []int64{admin.User.ID, lawyer.User.ID} {
		firm.Client.AssertDatabaseHas("case_members", db.Values{"legal_case_id": created.ID, "user_id": member})
	}
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "legal_case.sealed", "subject_id": created.ID})
}

func wantEncryptedTitle(t testing.TB, firm *tests.Firm, created models.LegalCase) {
	t.Helper()

	if created.Title != models.SealedTitle || legalcase.TextOf(&created).Title != "Inventário sigiloso" || *legalcase.TextOf(&created).CaseNumber != sealedNumber {
		t.Errorf("the plain title is a placeholder and the real text is encrypted: %q", created.Title)
	}
	if strings.Contains(wantCiphertextOnly(t, firm, created.ID), "Inventário sigiloso") {
		t.Error("the title must not be stored in the clear")
	}
}

func caseWith(t testing.TB, firm *tests.Firm, where string) models.LegalCase {
	t.Helper()

	rows, err := db.Select[models.LegalCase](firm.Client.Context(), "SELECT * FROM legal_cases WHERE firm_id = ? AND "+where, firm.Model.ID)
	if err != nil || len(rows) != 1 {
		t.Fatalf("want one case where %s, got %d: %v", where, len(rows), err)
	}

	return rows[0]
}

func TestEncryptionAtRestLeavesNoPlaintextInAnyColumn(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := secretCase(firm, firm.Admin())

	if strings.Contains(wantCiphertextOnly(t, firm, row.ID), sealedDigits) {
		t.Error("the CNJ digits must not be stored in the clear")
	}
	var index *string
	stored := caseWith(t, firm, "id = "+strconv.FormatInt(row.ID, 10))
	index = stored.CaseNumberIndex
	if index == nil || len(*index) != 64 || strings.Contains(*index, sealedDigits) {
		t.Errorf("the blind index must be 64 hex characters: %v", index)
	}
	if got := legalcase.TextOf(&stored); got.Title != sealedTitle || *got.Description != sealedNotes {
		t.Errorf("the model must decrypt its own text: %+v", got.Title)
	}
	wantNoSealedText(t, fmt.Sprintf("%+v", stored))
}

func TestMembersSeeTheRealTextAndFindItByCNJNumber(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	secretCase(firm, admin)

	admin.Client().Get(casesPath).AssertOK().AssertProp("cases.data.0.title", sealedTitle).AssertProp("cases.data.0.is_sealed", true).
		AssertPropMissing("cases.data.1")
	admin.Client().Get(casesPath+"?q="+sealedDigits).AssertOK().AssertProp("cases.data.0.title", sealedTitle)
}

func TestNonMembersNeverSeeASealedCaseInTheRegistry(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	row := secretCase(firm, firm.Admin())
	firm.Case(func(c *models.LegalCase) { c.Title = "Processo comum" })
	outsider := firm.Lawyer().Client()

	index := outsider.Get(casesPath).AssertOK()
	wantNoSealedText(t, string(index.Body))
	index.AssertProp("cases.data.0.title", "Processo comum").AssertProp("cases.total", float64(1))
	for _, q := range []string{sealedDigits, "sigiloso", "Joaquim"} {
		outsider.Get(casesPath + "?q=" + q).AssertOK().AssertPropMissing("cases.data.0")
	}
	wantHidden(t, outsider, fmt.Sprintf("%s%d", casePath, row.ID))
}

func wantHidden(t testing.TB, outsider *laraveltest.Client, one string) {
	t.Helper()

	for _, res := range []*webtest.Response{outsider.Get(one + "/editar"), outsider.Put(one, sealedForm("Tentativa", false))} {
		wantNoSealedText(t, string(res.Body))
		res.AssertNotFound()
	}
	outsider.Post(one+"/membros", url.Values{"user_id": {"1"}}).AssertNotFound()
}

func TestOtherFirmsNeverSeeASealedCaseOrItsAllowListInvitations(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	admin, stranger := home.Admin(), other.Admin()
	row := secretCase(home, admin)

	res := stranger.Client().Get(fmt.Sprintf("%s%d/editar", casePath, row.ID))
	wantNoSealedText(t, string(res.Body))
	res.AssertNotFound()
	admin.Client().From(casesPath).WithoutRedirects().
		Post(fmt.Sprintf("%s%d/membros", casePath, row.ID), url.Values{"user_id": {strconv.FormatInt(stranger.User.ID, 10)}}).AssertInvalid("user_id")
}

func TestAMemberWithoutSealedManageEditsWithoutUnsealing(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.Lawyer()
	row := secretCase(firm, admin)
	actor := admin.User.ID
	if err := legalcase.AddMember(firm.Client.Context(), firm.Model.ID, row.ID, lawyer.User.ID, &actor); err != nil {
		t.Fatal(err)
	}
	form := sealedForm("Guarda — novo título", false)
	form.Set("description", "Nova anotação sigilosa")
	lawyer.Client().WithoutRedirects().Put(fmt.Sprintf("%s%d", casePath, row.ID), form).AssertFound()

	wantStillSealed(t, firm, row.ID)
	wantLogsWithoutText(t, firm, row.ID)
}

func wantStillSealed(t testing.TB, firm *tests.Firm, id int64) {
	t.Helper()

	after := caseWith(t, firm, "id = "+strconv.FormatInt(id, 10))
	if !after.IsSealed || legalcase.TextOf(&after).Title != "Guarda — novo título" {
		t.Error("the member's edit must keep the case sealed and store the new text")
	}
	if raw := wantCiphertextOnly(t, firm, id); strings.Contains(raw, "novo título") {
		t.Error("the new title must be encrypted")
	}
}

func wantLogsWithoutText(t testing.TB, firm *tests.Firm, id int64) {
	t.Helper()

	logs, err := db.Select[struct {
		Action   string `db:"action"`
		Metadata string `db:"metadata"`
	}](firm.Client.Context(), "SELECT action, metadata::text AS metadata FROM activity_log WHERE subject_type = 'LegalCase' AND subject_id = ?", id)
	if err != nil {
		t.Fatal(err)
	}
	for _, log := range logs {
		wantNoSealedText(t, log.Metadata)
		if strings.Contains(log.Metadata, "novo título") || strings.Contains(log.Metadata, "Nova anotação") || log.Action == "legal_case.unsealed" {
			t.Errorf("log %s leaks or unseals: %s", log.Action, log.Metadata)
		}
		if log.Action == "legal_case.updated" && strings.ReplaceAll(log.Metadata, " ", "") != `{"fields":["title","description"]}` {
			t.Errorf("the update log lists field names only: %s", log.Metadata)
		}
	}
}

func TestTheAllowListIsManagedWithTheSealedManagePermission(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, lawyer := firm.Admin(), firm.Lawyer()
	row := secretCase(firm, admin)
	path := fmt.Sprintf("%s%d/membros", casePath, row.ID)
	owner := admin.Client().From(casesPath).WithoutRedirects()

	owner.Post(path, url.Values{"user_id": {strconv.FormatInt(lawyer.User.ID, 10)}}).AssertFound()
	firm.Client.AssertDatabaseHas("case_members", db.Values{"legal_case_id": row.ID, "user_id": lawyer.User.ID})
	// A member without law.cases.sealed.manage may open the case but not change its list.
	tests.AssertForbidden(t, lawyer.Client().Delete(fmt.Sprintf("%s/%d", path, admin.User.ID)))
	owner.Delete(fmt.Sprintf("%s/%d", path, lawyer.User.ID)).AssertFound()
	lawyer.Client().Get(fmt.Sprintf("%s%d/editar", casePath, row.ID)).AssertNotFound()
	// The last member cannot be removed: the case would become unreachable.
	owner.Delete(fmt.Sprintf("%s/%d", path, admin.User.ID)).AssertInvalid("user_id")
	firm.Client.AssertDatabaseHas("case_members", db.Values{"legal_case_id": row.ID, "user_id": admin.User.ID})
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "legal_case.member_added", "subject_id": row.ID})
}

func TestPartnersWithSealedManageSeeEverySealedCase(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	row := secretCase(home, home.Admin())
	partner, former := home.Admin(), home.Admin()
	deactivate(t, former)
	one := fmt.Sprintf("%s%d", casePath, row.ID)

	partner.Client().Get(one + "/editar").AssertOK()
	partner.Client().WithoutRedirects().Post(one+"/membros", url.Values{"user_id": {strconv.FormatInt(partner.User.ID, 10)}}).AssertFound()
	home.Client.AssertDatabaseHas("case_members", db.Values{"legal_case_id": row.ID, "user_id": partner.User.ID})
	// A deactivated partner is refused by the firm check before any case lookup.
	tests.AssertForbidden(t, former.Client().Get(one+"/editar"))
	other.Admin().Client().Get(one + "/editar").AssertNotFound()
}

func TestOnlySealedManagersMaySealACase(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	lawyer := firm.Lawyer().Client().WithoutRedirects()

	lawyer.Get(casesPath+"/novo").AssertOK().AssertProp("can_manage_sealed", false)
	lawyer.Post(casesPath, sealedForm("Tentativa de sigilo", true)).AssertFound()
	if caseTitled(t, firm, "Tentativa de sigilo").IsSealed {
		t.Error("a member without law.cases.sealed.manage cannot seal a case")
	}
}

func TestSealedTextIsNotFlashedAsOldInput(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	row := secretCase(firm, admin)
	form := sealedForm(sealedTitle, true)
	form.Set("status", "invalid")

	admin.Client().From(casesPath).WithoutRedirects().Put(fmt.Sprintf("%s%d", casePath, row.ID), form).AssertInvalid("status").
		AssertSessionMissingInput("title").AssertSessionMissingInput("description").AssertSessionMissingInput("opposing_party")
}

func TestTheBlindIndexDiffersBetweenFirms(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	ctx := firm.Client.Context()
	a, errA := sealed.IndexOf(ctx, sealed.LabelCNJ, 1, sealedNumber)
	b, errB := sealed.IndexOf(ctx, sealed.LabelCNJ, 2, sealedNumber)
	if errA != nil || errB != nil || a == b {
		t.Errorf("the index must be keyed per firm: %v %v", errA, errB)
	}
}
