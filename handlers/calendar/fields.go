package calendar

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"time"

	"go.laravel.com/date"
	"go.laravel.com/model"
	"go.laravel.com/validation"
	"go.laravel.com/web"

	"github.com/luisfelipeluis49/actaz/models"
	"github.com/luisfelipeluis49/actaz/support/deadlines"
	"github.com/luisfelipeluis49/actaz/support/zone"
)

const intradayNote = "Expediente reduzido e indisponibilidade valem para um único dia (Art. 224 §1º CPC): cadastre um dia por entrada."

// fieldsOf validates the cross-field rules and resolves the court references to
// stored ids.
func fieldsOf(ctx context.Context, in EntryInput) (models.EntryFields, error) {
	var errs validation.Errors
	kind := deadlines.EntryType(in.EntryType)
	intraday := kind == deadlines.EntryPartialHours || kind == deadlines.EntrySystemUnavailability
	rangeErrors(in, intraday, &errs)
	f := models.EntryFields{Scope: models.CalendarScope(in.Scope), AppliesTo: models.AppliesTo(in.AppliesTo), EntryType: kind}
	if err := resolveScope(ctx, in, &f, &errs); err != nil {
		return f, err
	}
	times(in, &f, intraday, &errs)
	if len(errs) > 0 {
		return f, &web.InputError{Fields: errs}
	}

	return withContent(f, in), nil
}

func rangeErrors(in EntryInput, intraday bool, errs *validation.Errors) {
	if in.EndsOn.Before(*in.StartsOn) {
		errs.Add("ends_on", "A data final não pode ser anterior à inicial.")
	}
	if intraday && *in.StartsOn != *in.EndsOn {
		errs.Add("ends_on", intradayNote)
	}
}

// withContent copies the validated dates and texts into the fields.
func withContent(f models.EntryFields, in EntryInput) models.EntryFields {
	f.StartsOn, f.EndsOn = *in.StartsOn, *in.EndsOn
	f.Title, f.LegalBasis = strings.TrimSpace(in.Title), strings.TrimSpace(in.LegalBasis)
	source := strings.TrimSpace(in.SourceURL)
	f.SourceURL = &source
	f.CivilHoliday = f.EntryType == deadlines.EntryHoliday && in.CivilHoliday != nil && *in.CivilHoliday

	return f
}

// resolveScope sets the segment, court and unit the scope names.
func resolveScope(ctx context.Context, in EntryInput, f *models.EntryFields, errs *validation.Errors) error {
	switch f.Scope {
	case models.ScopeSegment:
		if in.Segment == nil {
			errs.Add("segment", "Informe o segmento (J) do número CNJ.")
		}
		f.Segment = in.Segment
	case models.ScopeTribunal:
		return resolveTribunal(ctx, in, f, errs)
	case models.ScopeUnit:
		return resolveUnit(ctx, in, f, errs)
	}

	return nil
}

func resolveTribunal(ctx context.Context, in EntryInput, f *models.EntryFields, errs *validation.Errors) error {
	if in.CourtID != nil {
		found, err := model.Query[models.Court]().WhereEq("id", *in.CourtID).Exists(ctx)
		if err != nil {
			return err
		}
		if found {
			f.CourtID = in.CourtID

			return nil
		}
	}
	errs.Add("court_id", "Selecione o tribunal.")

	return nil
}

func resolveUnit(ctx context.Context, in EntryInput, f *models.EntryFields, errs *validation.Errors) error {
	if in.CourtUnitID != nil {
		unit, err := model.Query[models.CourtUnit]().WhereEq("id", *in.CourtUnitID).First(ctx)
		if err == nil {
			f.CourtID, f.CourtUnitID = &unit.CourtID, &unit.ID

			return nil
		}
		if !errors.Is(err, sql.ErrNoRows) {
			return err
		}
	}
	errs.Add("court_unit_id", "Selecione a unidade (comarca, foro ou vara).")

	return nil
}

// times parses the start and end times, kept only for single-day entries, and
// checks the outage minutes and the required time.
func times(in EntryInput, f *models.EntryFields, intraday bool, errs *validation.Errors) {
	starts := parseTime(*in.StartsOn, in.StartsTime, "starts_time", errs)
	ends := parseTime(*in.EndsOn, in.EndsTime, "ends_time", errs)
	if f.EntryType == deadlines.EntrySystemUnavailability && in.OutageDaytimeMinutes == nil {
		errs.Add("outage_daytime_minutes", "Informe quantos minutos o sistema ficou indisponível entre 6h e 23h (0 se nenhum).")
	}
	if intraday && starts == nil && ends == nil {
		errs.Add("starts_time", "Informe o horário de início ou de término do expediente ou da indisponibilidade.")
	}
	if intraday {
		f.StartsAt, f.EndsAt = starts, ends
	}
}

func parseTime(day date.Date, value *string, field string, errs *validation.Errors) *time.Time {
	if value == nil || strings.TrimSpace(*value) == "" {
		return nil
	}
	clock, err := time.Parse("15:04", strings.TrimSpace(*value))
	if err != nil {
		errs.Add(field, "Informe um horário válido.")

		return nil
	}
	at := time.Date(day.Year, day.Month, day.Day, clock.Hour(), clock.Minute(), 0, 0, zone.Location).UTC()

	return &at
}

// outageOf is the outage details of a system_unavailability entry; empty for
// every other type. Unchecked boxes are recorded as false, so a new outage entry
// never falls back to the pre-#98 "extension granted" reading.
func outageOf(in EntryInput) models.OutageFields {
	if deadlines.EntryType(in.EntryType) != deadlines.EntrySystemUnavailability {
		return models.OutageFields{}
	}
	minutes, late, granted := 0, false, false
	if in.OutageDaytimeMinutes != nil {
		minutes = *in.OutageDaytimeMinutes
	}
	if in.OutageLateNight != nil {
		late = *in.OutageLateNight
	}
	if in.OutageExtensionGranted != nil {
		granted = *in.OutageExtensionGranted
	}

	return models.OutageFields{DaytimeMinutes: &minutes, LateNight: &late, ExtensionGranted: &granted}
}

// requiredReason is the trimmed note of a change, which must not be blank.
func requiredReason(value *string, field string) (string, error) {
	if value != nil {
		if note := strings.TrimSpace(*value); note != "" {
			return note, nil
		}
	}
	var errs validation.Errors
	errs.Add(field, "Informe o motivo da alteração.")

	return "", &web.InputError{Fields: errs}
}
