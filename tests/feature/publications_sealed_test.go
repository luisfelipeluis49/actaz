package feature_test

import (
	"strings"
	"testing"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/legalcase"
	"github.com/luisfelipeluis49/actaz/support/publications"
	"github.com/luisfelipeluis49/actaz/tests"
)

const sealedPubTextFragment = "parte autora para manifesta"

type sealedPubWorld struct {
	firm     *tests.Firm
	admin    *tests.Member
	outsider *tests.Member
	kase     models.LegalCase
}

type rawPubRow struct {
	RawText       string  `db:"raw_text"`
	RawPayload    string  `db:"raw_payload"`
	CaseNumber    *string `db:"case_number"`
	SourceURL     *string `db:"source_url"`
	SourceHash    *string `db:"source_hash"`
	SealedContent *string `db:"sealed_content"`
}

func newSealedPubWorld(t *testing.T, sealed bool) sealedPubWorld {
	t.Helper()

	firm := tests.NewFirm(t)
	admin, outsider := firm.Admin(), firm.Lawyer()
	number := pubCaseNumber
	kase := firm.Case(func(c *models.LegalCase) { c.Title = "Guarda — processo sigiloso"; c.CaseNumber = &number })
	if sealed {
		if err := legalcase.Seal(firm.Client.Context(), &kase, admin.User.ID); err != nil {
			t.Fatal(err)
		}
	}

	return sealedPubWorld{firm: firm, admin: admin, outsider: outsider, kase: kase}
}

func (w sealedPubWorld) importItems(t *testing.T, items []map[string]any) {
	t.Helper()

	caseFrom := date.Date{Year: 2026, Month: 11, Day: 23}
	plan := publications.Plan{From: date.Date{Year: 2026, Month: 11, Day: 26}, To: date.Date{Year: 2026, Month: 12, Day: 1}, CaseFrom: &caseFrom}
	if _, err := publications.ImportForFirm(w.firm.Client.Context(), publications.NewFake(items), w.firm.Model.ID, plan); err != nil {
		t.Fatal(err)
	}
}

func rawPub(t *testing.T, firm *tests.Firm, id int64) rawPubRow {
	t.Helper()

	rows, err := db.Select[rawPubRow](firm.Client.Context(),
		`SELECT raw_text, raw_payload::text AS raw_payload, case_number, source_url, source_hash, sealed_content FROM publications WHERE id = ?`, id)
	if err != nil || len(rows) != 1 {
		t.Fatalf("raw publication = %d, %v", len(rows), err)
	}

	return rows[0]
}

func wantEncryptedPub(t *testing.T, row rawPubRow) {
	t.Helper()

	if row.RawText != "" || row.RawPayload != "{}" || row.CaseNumber != nil || row.SourceURL != nil || row.SourceHash != nil {
		t.Fatalf("plain columns leaked: %+v", row)
	}
	if row.SealedContent == nil || strings.Contains(*row.SealedContent, sealedPubTextFragment) || strings.Contains(*row.SealedContent, "1000123") {
		t.Fatalf("sealed_content invalid: %v", row.SealedContent)
	}
}

func TestAnImportedPublicationOfASealedCaseIsEncryptedAtRest(t *testing.T) {
	t.Parallel()
	w := newSealedPubWorld(t, true)
	w.importItems(t, djenFixture(t, "comunicacao.json"))
	pub := storedPub(t, w.firm, "900000001")
	if pub.LegalCaseID == nil || *pub.LegalCaseID != w.kase.ID {
		t.Fatalf("expected match via blind index, got %+v", pub)
	}
	wantEncryptedPub(t, rawPub(t, w.firm, pub.ID))
	wantDecryptedPubContent(t, publications.ContentOf(pub))
	wantSealedPubVisibility(t, w, pub)
	wantSealedRevisionOnUpdate(t, w)
}

func wantDecryptedPubContent(t *testing.T, c models.PublicationContent) {
	t.Helper()

	if !strings.Contains(c.RawText, sealedPubTextFragment) || c.CaseNumber == nil || *c.CaseNumber != pubCaseNumber || c.SourceURL == nil || c.SourceHash == nil {
		t.Fatalf("content = %+v", c)
	}
}

func wantSealedPubVisibility(t *testing.T, w sealedPubWorld, pub *models.Publication) {
	t.Helper()

	if !strings.Contains(w.admin.Client().Get(pubPath(*pub)).AssertOK().Body, pubCaseNumber) {
		t.Error("case member must see case number")
	}
	w.outsider.Client().Get(pubPath(*pub)).AssertNotFound()
	if strings.Contains(w.outsider.Client().Get("/erp/juridico/publicacoes?status=all").Body, pubCaseNumber) {
		t.Error("non-member saw sealed case number in listing")
	}
}

func wantSealedRevisionOnUpdate(t *testing.T, w sealedPubWorld) {
	t.Helper()

	items := djenFixture(t, "comunicacao.json")
	items[0] = cancelledFixture(t)
	w.importItems(t, items)
	pub := storedPub(t, w.firm, "900000001")
	if pub.SourceActive || pub.SealedContent == nil || rawPub(t, w.firm, pub.ID).RawPayload != "{}" {
		t.Fatalf("updated sealed publication = %+v", pub)
	}
	rev, err := model.Query[models.PublicationRevision]().WhereEq("publication_id", pub.ID).First(w.firm.Client.Context())
	if err != nil || len(rev.RawPayload.V) != 0 || rev.SealedPayload == nil {
		t.Fatalf("revision = %+v, %v", rev, err)
	}
	if text, _ := publications.PayloadOf(&rev)["texto"].(string); !strings.Contains(text, sealedPubTextFragment) {
		t.Errorf("decrypted revision payload = %v", rev.SealedPayload)
	}
}

func TestSealingAndUnsealingACaseEncryptsAndRestoresItsPublications(t *testing.T) {
	t.Parallel()
	w := newSealedPubWorld(t, false)
	w.importItems(t, djenFixture(t, "comunicacao.json"))
	pub := storedPub(t, w.firm, "900000001")
	if pub.SealedContent != nil || !strings.Contains(pub.RawText, sealedPubTextFragment) {
		t.Fatalf("initial pub = %+v", pub)
	}
	if err := legalcase.Seal(w.firm.Client.Context(), &w.kase, w.admin.User.ID); err != nil {
		t.Fatal(err)
	}
	wantEncryptedPub(t, rawPub(t, w.firm, pub.ID))
	if err := legalcase.Unseal(w.firm.Client.Context(), &w.kase); err != nil {
		t.Fatal(err)
	}
	row := rawPub(t, w.firm, pub.ID)
	if row.SealedContent != nil || !strings.Contains(row.RawText, sealedPubTextFragment) || row.CaseNumber == nil || *row.CaseNumber != pubCaseNumber {
		t.Fatalf("unsealed pub = %+v", row)
	}
}

func TestLinkingAPublicationToASealedCaseEncryptsIt(t *testing.T) {
	t.Parallel()
	w := newSealedPubWorld(t, true)
	num := "0001234-32.2023.5.02.0001"
	pub := w.firm.Publication(func(p *models.Publication) { p.RawText, p.CaseNumber = "<p>Intimação sigilosa de teste.</p>", &num })

	wantSaved(t, w.admin.Client().WithoutRedirects().PostJSON(pubPath(pub)+"/processo", map[string]any{"legal_case_id": w.kase.ID}))

	row := rawPub(t, w.firm, pub.ID)
	if row.RawText != "" || row.CaseNumber != nil || row.SealedContent == nil || strings.Contains(*row.SealedContent, "sigilosa") {
		t.Fatalf("linked row not encrypted: %+v", row)
	}
	got := reloadedPublication(t, w.firm, pub.ID)
	if !strings.Contains(publications.ContentOf(&got).RawText, "sigilosa") {
		t.Fatal("content did not decrypt")
	}
}
