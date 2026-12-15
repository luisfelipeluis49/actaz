package feature_test

import (
	"context"
	"strings"
	"testing"
	"time"

	"go.laravel.com/crypt"
	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/laraveltest"
	"go.laravel.com/model"
	"go.laravel.com/webtest"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/services"
	"github.com/luisfelipeluis49/actaz/services/domicilio"
	"github.com/luisfelipeluis49/actaz/support/domicilioapi"
	"github.com/luisfelipeluis49/actaz/tests"
)

const (
	domCNJ    = "0001234-03.2026.8.26.0100"
	domCPF    = "52998224725"
	domSecret = "s3gr3d0-do-cliente-nao-revelar"
	domPath   = "/erp/juridico/domicilio"
)

type domicilioWorld struct {
	t                        testing.TB
	firmA, firmB             *tests.Firm
	admin, autonomous        *tests.Member
	supervised, collaborator *tests.Member
	adminB                   *tests.Member
	caseA                    models.LegalCase
	client                   models.DomicilioClient
	fake                     *domicilioapi.FakeAPI
}

func newDomicilioWorld(t testing.TB) domicilioWorld {
	t.Helper()
	firmA, firmB := tests.TwoFirms(t)
	fake := domicilioapi.NewFakeAPI()
	services.From(firmA.Client.Context()).DomicilioAPI = fake
	admin, autonomous := firmA.Admin(), firmA.Lawyer()
	caseA := newDomCase(firmA, autonomous)
	client := newReadyDomClient(t, firmA, autonomous)

	return domicilioWorld{
		t: t, firmA: firmA, firmB: firmB, admin: admin, autonomous: autonomous,
		supervised: firmA.Supervised(), collaborator: firmA.Staff(), adminB: firmB.Admin(),
		caseA: caseA, client: client, fake: fake,
	}
}

func newDomCase(f *tests.Firm, owner *tests.Member) models.LegalCase {
	num := domCNJ

	return f.Case(func(c *models.LegalCase) {
		c.Title, c.CaseNumber, c.ResponsibleUserID = "Ação de cobrança", &num, &owner.User.ID
	})
}

func newReadyDomClient(t testing.TB, f *tests.Firm, rep *tests.Member) models.DomicilioClient {
	t.Helper()
	contact := f.Contact(func(c *models.Contact) { c.ContactType, c.Name = "client", "Comercial Exemplo" })
	client := seedDomClientRow(t, f, contact.ID)
	repRow := models.DomicilioRepresentative{
		FirmID: f.Model.ID, DomicilioClientID: client.ID, UserID: rep.User.ID,
		CPF: crypt.NewEncrypted(domCPF), CPFHint: "25",
	}
	tests.Insert(t, f.Client, &repRow)
	sec := models.DomicilioSecret{ClientID: "cliente-api", ClientSecret: domSecret}
	cred := models.DomicilioCredential{FirmID: f.Model.ID, DomicilioClientID: client.ID, Secret: crypt.NewEncrypted(sec)}
	tests.Insert(t, f.Client, &cred)

	return client
}

func seedDomClientRow(t testing.TB, f *tests.Firm, contactID int64) models.DomicilioClient {
	t.Helper()
	repOn, authOn, dpaOn := domDate(2027, 1, 4), domDate(2027, 1, 5), domDate(2027, 1, 5)
	repRef, authBy, authRef, dpaRef := "E-mail do cliente de 04/01/2027", "Diretora jurídica", "Termo de autorização nº 1", "Contrato, cláusula 12"
	row := models.DomicilioClient{
		FirmID: f.Model.ID, ContactID: contactID, CNPJ: "11222333000181", LegalName: "Comercial Exemplo Ltda.",
		LegalNature: models.DomicilioNaturePrivate, RepresentationConfirmedOn: &repOn, RepresentationReference: &repRef,
		AuthorizationSignedOn: &authOn, AuthorizationSignedBy: &authBy, AuthorizationReference: &authRef,
		DPASignedOn: &dpaOn, DPAReference: &dpaRef, MonitoringEnabled: true,
	}
	tests.Insert(t, f.Client, &row)

	return row
}

func domDate(year int, month time.Month, day int) date.Date {
	return date.Date{Year: year, Month: month, Day: day}
}

func (w domicilioWorld) travelTo(iso string) {
	w.t.Helper()
	at, err := time.Parse(time.RFC3339, iso)
	if err != nil {
		w.t.Fatalf("bad instant %q: %v", iso, err)
	}
	w.firmA.Client.TravelTo(at)
}

func (w domicilioWorld) sync(today date.Date) {
	w.t.Helper()
	if _, err := domicilio.SyncAll(w.firmA.Client.Context(), w.fake, today); err != nil {
		w.t.Fatalf("SyncAll failed: %v", err)
	}
}

func (w domicilioWorld) comm(sourceID string) models.DomicilioCommunication {
	w.t.Helper()
	c, err := model.Query[models.DomicilioCommunication]().WhereEq("firm_id", w.firmA.Model.ID).
		WhereEq("source_id", sourceID).First(w.firmA.Client.Context())
	if err != nil {
		w.t.Fatalf("comm %q: %v", sourceID, err)
	}

	return c
}

func (w domicilioWorld) deadlines(caseID int64) []models.Deadline {
	w.t.Helper()
	rows, err := model.Query[models.Deadline]().WhereEq("legal_case_id", caseID).OrderBy("id").Get(w.firmA.Client.Context())
	if err != nil {
		w.t.Fatal(err)
	}

	return rows
}

func (w domicilioWorld) as(m *tests.Member) *laraveltest.Client {
	return m.Client().WithoutRedirects()
}

func domItem(id, kind, sent string, days int) map[string]any {
	return map[string]any{
		"numeroComunicacao": id, "numeroProcesso": "00012340320268260100",
		"tipoComunicacao": kind, "tribunalOrigem": "TJSP", "varaJudicial": "1ª Vara Cível",
		"dataComunicacao": sent, "prazo": days, "tipoPrazo": "DIAS", "status": "EM_CURSO",
		"ehComunicacaoPessoal": true, "nivelSigilo": "0",
		"linksDocumentos": []any{"https://tribunal.invalid/nao-guardar"},
		"destinatarios":   []any{map[string]any{"nome": "Parte Contrária", "documento": "12345678909"}},
	}
}

func wantDomRedirect(t testing.TB, res *webtest.Response) *webtest.Response {
	t.Helper()
	if res.Status != 302 && res.Status != 303 {
		t.Fatalf("status %d, want redirect: %.300s", res.Status, res.Body)
	}

	return res
}

func assertDBCount(t testing.TB, ctx context.Context, table string, want int) {
	t.Helper()
	type cnt struct {
		N int `db:"n"`
	}
	rows, err := db.Select[cnt](ctx, "SELECT count(*) AS n FROM "+table)
	if err != nil || len(rows) == 0 || rows[0].N != want {
		t.Fatalf("%s count = %+v (err=%v), want %d", table, rows, err, want)
	}
}

func assertTableLacks(t testing.TB, ctx context.Context, query, needle string) {
	t.Helper()
	type txt struct {
		V string `db:"v"`
	}
	rows, err := db.Select[txt](ctx, query)
	if err != nil {
		t.Fatal(err)
	}
	if len(rows) == 0 || rows[0].V == "" || strings.Contains(rows[0].V, needle) {
		t.Fatalf("query %q unexpectedly empty or contains %q: %+v", query, needle, rows)
	}
}
