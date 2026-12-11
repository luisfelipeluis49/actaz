package feature_test

import (
	"fmt"
	"net/url"
	"slices"
	"strconv"
	"strings"
	"testing"

	"go.laravel.com/db"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	credLogin    = "advogada.esaj.123"
	credPassword = "S3nh@-do-Portal!"
	credNotes    = "Token A3 na gaveta 2"
	vaultPath    = "/erp/juridico/cofre"
)

func credCourt(c *models.CourtCredential) { c.CourtRef = ptr("8.26") }

func ptr[T any](v T) *T { return &v }

func wantNoSecret(t testing.TB, text string) {
	t.Helper()

	for _, secret := range []string{credLogin, credPassword, credNotes} {
		if strings.Contains(text, secret) {
			t.Fatalf("a credential value leaked into %.80q", text)
		}
	}
}

type rawCredential struct {
	Raw string `db:"raw"`
}

func TestStoringACredentialEncryptsItAtRestAndLogsNoValues(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin := firm.Admin()
	admin.Client().WithoutRedirects().Post(vaultPath, url.Values{"portal_name": {"PJe TRT2"}, "court_ref": {"5.02"},
		"portal_login": {credLogin}, "portal_password": {credPassword}, "portal_notes": {credNotes}}).AssertFound()

	stored, err := model.Query[models.CourtCredential]().WhereEq("firm_id", firm.Model.ID).First(firm.Client.Context())
	if err != nil || stored.Login.Value != credLogin || *stored.CourtRef != "5.02" {
		t.Fatalf("stored credential %v: %v", stored.CourtRef, err)
	}
	wantNoSecret(t, fmt.Sprintf("%+v", stored))
	wantEncryptedAtRest(t, firm, stored.ID)
	wantOneCredentialLog(t, firm, "court_credential.created")
}

func wantEncryptedAtRest(t testing.TB, firm *tests.Firm, id int64) {
	t.Helper()

	raw, err := db.Select[rawCredential](firm.Client.Context(),
		"SELECT login || '|' || password || '|' || COALESCE(notes, '') AS raw FROM court_credentials WHERE id = ?", id)
	if err != nil || len(raw) != 1 {
		t.Fatalf("raw row: %v", err)
	}
	wantNoSecret(t, raw[0].Raw)
}

type logRow struct {
	Metadata string `db:"metadata"`
}

func wantOneCredentialLog(t testing.TB, firm *tests.Firm, action string) {
	t.Helper()

	logs, err := db.Select[logRow](firm.Client.Context(),
		"SELECT metadata::text AS metadata FROM activity_log WHERE subject_type = 'CourtCredential' AND action = ?", action)
	if err != nil || len(logs) != 1 {
		t.Fatalf("want one %s log, got %d: %v", action, len(logs), err)
	}
	wantNoSecret(t, logs[0].Metadata)
}

func TestTheVaultListsLabelsOnly(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	home.Credential(credLogin, credPassword, credNotes, credCourt)
	other.Credential(credLogin, credPassword, credNotes, credCourt)

	res := home.Admin().Client().Get(vaultPath)
	wantNoSecret(t, string(res.Body))
	res.AssertOK().AssertInertia("Erp/Law/Credentials/Index").
		AssertProp("credentials.0.portal_name", "e-SAJ TJSP").AssertPropMissing("credentials.0.login").
		AssertPropMissing("credentials.0.password").AssertPropMissing("credentials.1")
	tests.AssertForbidden(t, home.Staff().Client().Get(vaultPath))
}

func TestRevealingRequiresTheCurrentPasswordAndIsLoggedWithoutValues(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	cred := firm.Credential(credLogin, credPassword, credNotes)
	path := fmt.Sprintf("%s/%d/revelacao", vaultPath, cred.ID)
	admin := tests.JSON(firm.Admin().Client())

	wrong := admin.PostJSON(path, map[string]any{"password": "errada"})
	wantNoSecret(t, string(wrong.Body))
	tests.AssertValidation422(t, wrong, "password")
	firm.Client.AssertDatabaseMissing("activity_log", db.Values{"action": "court_credential.revealed"})

	wantRevealed(t, admin.PostJSON(path, map[string]any{"password": tests.Password}).AssertOK())
	firm.Client.AssertDatabaseHas("activity_log", db.Values{"action": "court_credential.revealed", "subject_id": cred.ID})
	tests.AssertForbidden(t, tests.JSON(firm.Staff().Client()).PostJSON(path, map[string]any{"password": tests.Password}))
}

func wantRevealed(t testing.TB, ok *webtest.Response) {
	t.Helper()

	if ok.Header.Get("Cache-Control") != "no-store" {
		t.Errorf("a reveal must not be cached: %q", ok.Header.Get("Cache-Control"))
	}
	body := ok.JSON[map[string]any]()
	if body["login"] != credLogin || body["password"] != credPassword || body["notes"] != credNotes {
		t.Errorf("reveal body %v", body)
	}
}

func TestCredentialsOfASealedCaseFollowItsAllowList(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	admin, outsider := firm.Admin(), firm.Lawyer()
	sealed := firm.SealedCase(admin, func(c *models.LegalCase) { c.Title = "Caso sigiloso" })
	cred := firm.Credential(credLogin, credPassword, credNotes, func(c *models.CourtCredential) { c.LegalCaseID = &sealed.ID })

	list := outsider.Client().Get(vaultPath).AssertOK()
	list.AssertPropMissing("credentials.0").AssertPropMissing("cases.0")
	path := fmt.Sprintf("%s/%d/revelacao", vaultPath, cred.ID)
	hidden := tests.JSON(outsider.Client()).PostJSON(path, map[string]any{"password": tests.Password})
	hidden.AssertNotFound()
	linked := outsider.Client().From(vaultPath).Post(vaultPath, url.Values{"portal_name": {"PJe"}, "portal_login": {"x"},
		"portal_password": {"y"}, "legal_case_id": {strconv.FormatInt(sealed.ID, 10)}})
	linked.AssertInvalid("legal_case_id")
	tests.JSON(admin.Client()).PostJSON(path, map[string]any{"password": tests.Password}).AssertOK()
}

func TestOtherFirmsCredentialsAreNotFound(t *testing.T) {
	t.Parallel()

	home, other := tests.TwoFirms(t)
	cred := home.Credential(credLogin, credPassword, credNotes)
	stranger := tests.JSON(other.Admin().Client())
	one := fmt.Sprintf("%s/%d", vaultPath, cred.ID)

	stranger.PostJSON(one+"/revelacao", map[string]any{"password": tests.Password}).AssertNotFound()
	stranger.PutJSON(one, map[string]any{"portal_name": "x", "portal_login": "y"}).AssertNotFound()
	stranger.Delete(one).AssertNotFound()
	other.Admin().Client().Get(vaultPath).AssertOK().AssertPropMissing("credentials.0")
}

func TestUpdatingKeepsLoginPasswordAndNotesWhenLeftBlank(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	cred := firm.Credential(credLogin, credPassword, credNotes, credCourt)
	admin := firm.Admin().Client().WithoutRedirects()
	one := fmt.Sprintf("%s/%d", vaultPath, cred.ID)

	// The page never receives login or notes, so a blank field keeps the stored value.
	admin.Put(one, url.Values{"portal_name": {"e-SAJ"}, "court_ref": {"8.26"}}).AssertFound()
	updated := reloadCredential(t, firm, cred.ID)
	if updated.PortalName != "e-SAJ" || !keepsSecrets(updated) {
		t.Errorf("blank fields must keep the stored values: %+v", updated.PortalName)
	}
	wantUpdateLog(t, firm)
	wantReplacedAndCleared(t, firm, cred.ID, one)
}

func wantReplacedAndCleared(t testing.TB, firm *tests.Firm, id int64, path string) {
	t.Helper()

	firm.Admin().Client().WithoutRedirects().Put(path,
		url.Values{"portal_name": {"e-SAJ"}, "portal_login": {"novo.login"}, "portal_clear_notes": {"1"}}).AssertFound()
	updated := reloadCredential(t, firm, id)
	if updated.Login.Value != "novo.login" || updated.Notes != nil {
		t.Error("a new login must replace the old and clearing must drop the notes")
	}
}

func keepsSecrets(c models.CourtCredential) bool {
	return c.Login.Value == credLogin && c.Password.Value == credPassword && c.Notes.Value == credNotes
}

func wantUpdateLog(t testing.TB, firm *tests.Firm) {
	t.Helper()

	logs, _ := db.Select[logRow](firm.Client.Context(), "SELECT metadata::text AS metadata FROM activity_log WHERE action = 'court_credential.updated'")
	if len(logs) != 1 || strings.ReplaceAll(logs[0].Metadata, " ", "") != `{"fields":["portal_name"]}` {
		t.Errorf("update log %v", logs)
	}
}

func reloadCredential(t testing.TB, firm *tests.Firm, id int64) models.CourtCredential {
	t.Helper()

	row, err := model.Find[models.CourtCredential](firm.Client.Context(), id)
	if err != nil {
		t.Fatal(err)
	}

	return row
}

func TestAPasswordIsRequiredWhenCreating(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	res := firm.Admin().Client().From(vaultPath).WithoutRedirects().Post(vaultPath,
		url.Values{"portal_name": {"PJe"}, "portal_login": {credLogin}, "portal_notes": {credNotes}})

	res.AssertInvalid("portal_password")
	wantNoSecret(t, string(res.Body))
}

func TestTheVaultLinkIsOnlyOfferedToProfilesThatMayOpenIt(t *testing.T) {
	t.Parallel()

	firm := tests.NewFirm(t)
	if offersVault(firm.Staff()) {
		t.Error("a collaborator must not be offered the vault")
	}
	tests.AssertForbidden(t, firm.Staff().Client().Get(vaultPath))
	if !offersVault(firm.Admin()) {
		t.Error("an administrator must be offered the vault")
	}
}

func offersVault(member *tests.Member) bool {
	keys := member.Client().Get("/erp/juridico/agenda").AssertOK().Prop[[]string]("auth.permissions")

	return slices.Contains(keys, "law.credentials.view")
}
