package models

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"strconv"
	"time"

	"go.laravel.com/model"

	"github.com/luisfelipeluis49/actaz/support/courtref"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

// Court is a tribunal identified by its CNJ segment and code (J.TR, Res. CNJ
// 65/2008). It is global reference data (ADR 0012): no firm owns it.
type Court struct {
	ID           int64     `json:"id"`
	Segment      int       `json:"segment"`
	TribunalCode int       `json:"tribunal_code"`
	Acronym      string    `json:"acronym"`
	Name         string    `json:"name"`
	State        *string   `json:"state"`
	TimeZone     *string   `json:"time_zone"`
	CreatedAt    time.Time `json:"created_at"`
	UpdatedAt    time.Time `json:"updated_at"`
}

// TableName is the plural table's real name.
func (Court) TableName() string { return "courts" }

// Code is the J.TR code, e.g. 8.26.
func (c Court) Code() string { return fmt.Sprintf("%d.%02d", c.Segment, c.TribunalCode) }

// Label is the name shown in selects.
func (c Court) Label() string { return c.Acronym + " — " + c.Code() }

// CourtUnit is the optional hierarchy below a court: comarca, foro regional,
// subseção, fórum, vara.
type CourtUnit struct {
	ID           int64     `json:"id"`
	CourtID      int64     `json:"court_id"`
	ParentID     *int64    `json:"parent_id"`
	Kind         string    `json:"kind"`
	Name         string    `json:"name"`
	ExternalCode *string   `json:"external_code"`
	Active       bool      `json:"active" db:",default"`
	TimeZone     *string   `json:"time_zone"`
	CreatedAt    time.Time `json:"created_at"`
	UpdatedAt    time.Time `json:"updated_at"`
}

// TableName is the plural table's real name.
func (CourtUnit) TableName() string { return "court_units" }

// CourtCalendarYear marks a year whose calendar for the court is complete.
// Without it a deadline keeps a coverage warning.
type CourtCalendarYear struct {
	ID         int64     `json:"id"`
	CourtID    int64     `json:"court_id"`
	Year       int       `json:"year"`
	LegalBasis string    `json:"legal_basis"`
	CreatedAt  time.Time `json:"created_at"`
	UpdatedAt  time.Time `json:"updated_at"`
}

// TableName is the plural table's real name.
func (CourtCalendarYear) TableName() string { return "court_calendar_years" }

// UnitKinds are the kinds a court unit may have.
var UnitKinds = []string{"comarca", "foro_regional", "subsecao", "forum", "vara", "upj", "nucleo", "turma", "other"}

// maxUnitDepth bounds a parent walk so a corrupted hierarchy never loops.
const maxUnitDepth = 10

// CourtFor is the court row a reference points at, or nil when the reference
// names no known court.
func CourtFor(ctx context.Context, ref courtref.Ref) (*Court, error) {
	if ref.Segment == 0 && ref.Tribunal == 0 {
		return nil, nil
	}
	row, err := model.Query[Court]().WhereEq("segment", int(ref.Segment)).WhereEq("tribunal_code", int(ref.Tribunal)).First(ctx)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}

	if err != nil {
		return nil, err
	}

	return &row, nil
}

// CourtsOrdered lists every court by segment then tribunal code.
func CourtsOrdered(ctx context.Context) ([]Court, error) {
	return model.Query[Court]().OrderBy("segment").OrderBy("tribunal_code").Get(ctx)
}

// FindOrCreateComarca returns the comarca of court keyed by externalCode,
// creating it on first use (TJSP municipality code, #25).
func FindOrCreateComarca(ctx context.Context, court *Court, name, externalCode string) (CourtUnit, error) {
	existing, err := model.Query[CourtUnit]().
		WhereEq("court_id", court.ID).
		WhereEq("external_code", externalCode).
		First(ctx)
	if err == nil {
		return existing, nil
	}
	if !errors.Is(err, sql.ErrNoRows) {
		return CourtUnit{}, err
	}
	unit := CourtUnit{CourtID: court.ID, Kind: "comarca", Name: name, ExternalCode: &externalCode}
	if err := model.Create(ctx, &unit); err != nil {
		return CourtUnit{}, err
	}

	return unit, nil
}

// UnitChain is the unit named in the reference and all its ancestors, when it
// belongs to the court.
func UnitChain(ctx context.Context, court *Court, ref courtref.Ref) ([]CourtUnit, error) {
	next, err := strconv.ParseInt(ref.Unit, 10, 64)
	if err != nil {
		return nil, nil
	}
	var chain []CourtUnit
	for range maxUnitDepth {
		unit, err := model.Query[CourtUnit]().WhereEq("id", next).WhereEq("court_id", court.ID).First(ctx)
		if err != nil {
			return chain, ignoreNoRows(err)
		}
		chain = append(chain, unit)
		if unit.ParentID == nil || inChain(chain, *unit.ParentID) {
			break
		}
		next = *unit.ParentID
	}

	return chain, nil
}

func ignoreNoRows(err error) error {
	if errors.Is(err, sql.ErrNoRows) {
		return nil
	}

	return err
}

func inChain(chain []CourtUnit, id int64) bool {
	for _, unit := range chain {
		if unit.ID == id {
			return true
		}
	}

	return false
}

// TimeZoneFor is the zone of the court where an act is filed (CPC Art. 213,
// parágrafo único): the unit's, else its ancestors', else the court's, else
// São Paulo. A value that is not a valid IANA zone is skipped, so a bad row
// never breaks a filing.
func TimeZoneFor(ctx context.Context, ref courtref.Ref) (string, error) {
	court, err := CourtFor(ctx, ref)
	if err != nil || court == nil {
		return zone.Name, err
	}
	chain, err := UnitChain(ctx, court, ref)
	if err != nil {
		return "", err
	}
	candidates := make([]*string, 0, len(chain)+1)
	for _, unit := range chain {
		candidates = append(candidates, unit.TimeZone)
	}

	return firstValidZone(append(candidates, court.TimeZone)), nil
}

func firstValidZone(candidates []*string) string {
	for _, name := range candidates {
		if name != nil && validZone(*name) {
			return *name
		}
	}

	return zone.Name
}

func validZone(name string) bool {
	_, err := time.LoadLocation(name)

	return err == nil
}

// CourtOption is a court or unit offered in the deadline form and the calendar
// pages (8.26 or 8.26/12).
type CourtOption struct {
	CourtID     int64  `json:"court_id"`
	CourtUnitID *int64 `json:"court_unit_id"`
	Code        string `json:"code"`
	Label       string `json:"label"`
	Segment     int    `json:"segment"`
}

// CourtOptions lists the seeded courts, each followed by its active units.
func CourtOptions(ctx context.Context) ([]CourtOption, error) {
	courts, err := CourtsOrdered(ctx)
	if err != nil {
		return nil, err
	}
	units, err := model.Query[CourtUnit]().WhereEq("active", true).OrderBy("name").OrderBy("id").Get(ctx)
	if err != nil {
		return nil, err
	}
	options := make([]CourtOption, 0, len(courts))
	for _, court := range courts {
		options = append(options, CourtOption{CourtID: court.ID, Code: court.Code(), Label: court.Label(), Segment: court.Segment})
		options = appendUnits(options, court, units)
	}

	return options, nil
}

func appendUnits(options []CourtOption, court Court, units []CourtUnit) []CourtOption {
	for _, unit := range units {
		if unit.CourtID != court.ID {
			continue
		}
		code := fmt.Sprintf("%s/%d", court.Code(), unit.ID)
		options = append(options, CourtOption{
			CourtID: court.ID, CourtUnitID: &unit.ID, Code: code, Segment: court.Segment,
			Label: court.Acronym + " — " + unit.Name + " — " + code,
		})
	}

	return options
}
