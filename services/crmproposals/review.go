package crmproposals

import (
	"context"
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/db"
	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/crmdates"
	"github.com/luisfelipeluis49/actaz/support/fees"
	"github.com/luisfelipeluis49/actaz/support/httperr"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// Parties identifies the client, firm, and responsible lawyer/OAB on a proposal.
type Parties struct {
	Client string  `db:"client" json:"client"`
	Firm   string  `db:"firm" json:"firm"`
	Lawyer *string `db:"lawyer" json:"lawyer"`
	OAB    *string `db:"oab" json:"oab"`
}

// Review is the current statutory assessment, parties, and seccional minimum of a draft.
type Review struct {
	Parties    Parties                     `json:"parties"`
	Assessment fees.Assessment             `json:"assessment"`
	Minimum    *models.SeccionalFeeMinimum `json:"minimum"`
	ServiceUF  *string                     `json:"service_uf"`
}

// Today returns the current civil date in São Paulo time.
func Today(ctx context.Context) date.Date {
	now := date.Now(ctx).In(zone.Location)

	return date.Date{Year: now.Year(), Month: now.Month(), Day: now.Day()}
}

// ValidUntil returns sentOn + days moved to the next business day (CC art. 132).
func ValidUntil(sentOn date.Date, days int) (date.Date, error) {
	base := time.Date(sentOn.Year, sentOn.Month, sentOn.Day, 0, 0, 0, 0, time.UTC)
	until, err := crmdates.ValidUntil(base, days)
	if err != nil {
		return date.Date{}, httperr.Field("validity_days", "Informe a validade entre 1 e 3.650 dias.")
	}

	return date.Date{Year: until.Year(), Month: until.Month(), Day: until.Day()}, nil
}

// Find loads one proposal scoped to firmID and opportunityID, or returns 404.
func Find(ctx context.Context, firmID, opportunityID, id int64) (models.Proposal, error) {
	row, err := model.Query[models.Proposal]().WhereEq("firm_id", firmID).
		WhereEq("opportunity_id", opportunityID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.Proposal{}, httperr.NotFound()
	}

	return row, err
}

// LockOpportunity acquires a FOR NO KEY UPDATE lock on the opportunity row.
func LockOpportunity(ctx context.Context, firmID, id int64) error {
	_, err := db.SelectOne[int64](ctx, "SELECT id FROM opportunities WHERE firm_id = ? AND id = ? FOR NO KEY UPDATE", firmID, id)
	if errors.Is(err, sql.ErrNoRows) {
		return httperr.NotFound()
	}

	return err
}

// DefaultUF returns the firm's configured default UF for proposals, or nil.
func DefaultUF(ctx context.Context, firmID int64) (*string, error) {
	return db.SelectOne[*string](ctx, "SELECT proposal_default_uf FROM firms WHERE id = ?", firmID)
}

// FindMinimum loads one seccional minimum scoped to firmID, or returns 404.
func FindMinimum(ctx context.Context, firmID, id int64) (models.SeccionalFeeMinimum, error) {
	row, err := model.Query[models.SeccionalFeeMinimum]().WhereEq("firm_id", firmID).WhereEq("id", id).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return models.SeccionalFeeMinimum{}, httperr.NotFound()
	}

	return row, err
}

// MatchingMinimum returns the seccional minimum matching serviceUF and practice area, if any.
func MatchingMinimum(ctx context.Context, firmID int64, opp models.Opportunity, terms ProposalTerms, serviceUF *string) (*models.SeccionalFeeMinimum, error) {
	if terms.MinimumID == nil {
		return nil, nil
	}
	row, err := model.Query[models.SeccionalFeeMinimum]().WhereEq("firm_id", firmID).WhereEq("id", *terms.MinimumID).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil || serviceUF == nil || row.UF != *serviceUF {
		return nil, err
	}
	if row.PracticeArea != nil && *row.PracticeArea != string(opp.PracticeArea) {
		return nil, nil
	}

	return &row, nil
}

// Calculate evaluates fees and seccional minimums for terms on opp.
func Calculate(ctx context.Context, firmID int64, opp models.Opportunity, terms ProposalTerms) (fees.Assessment, *models.SeccionalFeeMinimum, *string, error) {
	serviceUF, err := resolveServiceUF(ctx, firmID, terms.ServiceUF)
	if err != nil {
		return fees.Assessment{}, nil, nil, err
	}
	minimum, err := MatchingMinimum(ctx, firmID, opp, terms, serviceUF)
	if err != nil {
		return fees.Assessment{}, nil, nil, err
	}
	assessment := fees.Assess(terms.Fee, opp.PracticeArea, minimumCents(minimum))
	addMinimumFinding(&assessment, terms.MinimumID, minimum, terms.Fee.ProBono)

	return assessment, minimum, serviceUF, nil
}

func resolveServiceUF(ctx context.Context, firmID int64, uf *string) (*string, error) {
	if uf != nil {
		return uf, nil
	}

	return DefaultUF(ctx, firmID)
}

func minimumCents(m *models.SeccionalFeeMinimum) *int64 {
	if m == nil {
		return nil
	}

	return &m.MinimumCents
}

func addMinimumFinding(a *fees.Assessment, minimumID *int64, minimum *models.SeccionalFeeMinimum, proBono bool) {
	if minimumID != nil && minimum == nil {
		a.AddFinding(fees.Block, "minimum_invalid", "Selecione um serviço disponível para a UF e a área de atuação.", "CED, art. 48, § 6º; EOAB, art. 58, V")
		return
	}
	if minimum == nil && !proBono {
		a.AddFinding(fees.Warn, "minimum_unverified", "A proposta está sem referência de mínimo seccional. Confirme que verificou a tabela aplicável.", "CED, art. 48, § 6º; EOAB, art. 58, V")
	}
}

const partiesSQL = `SELECT contact.name AS client, firm.name AS firm, lawyer.name AS lawyer, registration.oab
	FROM contacts AS contact JOIN firms AS firm ON firm.id = contact.firm_id
	LEFT JOIN LATERAL (
		SELECT member.user_id, users.name FROM firm_user AS member
		JOIN profiles ON profiles.id = member.profile_id
		JOIN users ON users.id = member.user_id
		WHERE member.firm_id = ? AND member.active
		  AND profiles.name IN ('Administrator', 'AutonomousLawyer')
		  AND CASE WHEN ?::bigint IS NULL THEN member.user_id = ? ELSE member.id = ? END
	) AS lawyer ON true
	LEFT JOIN LATERAL (
		SELECT 'OAB/' || state || ' ' || number AS oab FROM member_oab_registrations
		WHERE firm_id = ? AND user_id = lawyer.user_id AND active
		ORDER BY (state = ?) DESC NULLS LAST, (kind = 'principal') DESC, id LIMIT 1
	) AS registration ON true
	WHERE contact.firm_id = ? AND contact.id = ?`

// BuildReview computes the complete review of a draft proposal.
func BuildReview(ctx context.Context, firm models.Firm, opp models.Opportunity, authorID int64, terms ProposalTerms) (Review, error) {
	assessment, minimum, serviceUF, err := Calculate(ctx, firm.ID, opp, terms)
	if err != nil {
		return Review{}, err
	}
	parties, err := loadParties(ctx, firm, opp, authorID, serviceUF)
	if err != nil {
		return Review{}, err
	}
	terms.CheckRequired(parties, &assessment)

	return Review{Parties: parties, Assessment: assessment, Minimum: minimum, ServiceUF: serviceUF}, nil
}

func loadParties(ctx context.Context, firm models.Firm, opp models.Opportunity, authorID int64, serviceUF *string) (Parties, error) {
	parties, err := db.SelectOne[Parties](ctx, partiesSQL,
		firm.ID, opp.ResponsibleMemberID, authorID, opp.ResponsibleMemberID, firm.ID, serviceUF, firm.ID, opp.ContactID)
	if errors.Is(err, sql.ErrNoRows) {
		return Parties{}, httperr.NotFound()
	}
	if err != nil {
		return Parties{}, err
	}
	applyPublishedIdentity(&parties, firm, serviceUF)

	return parties, nil
}

func applyPublishedIdentity(parties *Parties, firm models.Firm, serviceUF *string) {
	identity, ok := firm.PublishedSiteIdentity()
	if !ok || len(identity.Registrations) == 0 {
		return
	}
	reg := identity.Registrations[0]
	for _, r := range identity.Registrations {
		if serviceUF != nil && r.State == *serviceUF {
			reg = r
			break
		}
	}
	parties.Lawyer = identity.ResponsibleName
	oabText := fmt.Sprintf("OAB/%s %s", reg.State, reg.Number)
	parties.OAB = &oabText
}

// ReviewDigest returns the SHA-256 digest binding the encrypted terms and review state.
func ReviewDigest(proposal models.Proposal, opp models.Opportunity, review Review) string {
	h := sha256.New()
	_, _ = h.Write([]byte(proposal.Terms))
	raw, _ := json.Marshal([]any{proposal.ID, opp.PracticeArea, review})
	_, _ = h.Write(raw)

	return hex.EncodeToString(h.Sum(nil))
}
